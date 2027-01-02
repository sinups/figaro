# Figaro: the program

The engine that controls the computer (macOS and Windows) runs in the background. Any agent (Claude Code, Codex or your own script) drives it from the command line. The window shows what the engine is doing right now.

- How it is built: `ARCHITECTURE.md`.
- The engine's protocol: `ENGINE_V0.md`.

The interface is in English, Russian, Spanish, French or Romanian: the system's language when it is one of them, English otherwise. Choose another in “How it works” → “Language of the program”: the window, the panel and the questions change at once. `FIGARO_LANG=en`, `ru`, `es`, `fr` or `ro` does the same for one command. The labels are quoted here in English. Spanish, French and Romanian are in `crates/lang/tr/*.json`, keyed by the English text; after changing texts run `scripts/tr-strings.py --update`, translate the empty lines, and `scripts/tr-strings.py --check` lists what is still missing.

You can give commands in either language: “open Calculator” and “yes”, «открой Калькулятор» and «да». On macOS speech recognition takes this choice into account: the recognition that comes with Figaro looks for the languages of the program and of the system, that of the program first, and English; Whisper tells the language by the sound and, when in doubt, prefers the program's and the system's (a phrase under 5 s is taken to be in one of those or in Russian, English or Romanian); Apple's recognizer knows one language at a time and takes the program's. `locale` in `dictation.json` (for example `ru-RU`) wins over both. Romanian, Spanish and French can be spoken too: choose one in “Dictation” → “Language you speak” for Apple's recognizer; Whisper hears it by itself. Figaro answers in the language of the phrase, whatever the window's language, and on a Mac reads a Russian or Romanian answer with a voice of that language (Milena, Ioana) when one is installed and the system speaks another. The made-up programs of `pilot compare` and of the engine's self-test are in Russian, as they are test data.

## Building and permissions

```
./bundle.sh                     # dist/Figaro.app
cargo test --release            # unit tests
```

`bundle.sh` signs the program with a permanent local certificate. The certificate is created in `signing/` by the first build and never goes into the repository. That is why macOS permissions survive a rebuild. The first build also marks the certificate as trusted for signing code, and macOS asks for your password once; without that, `codesign` refuses it and the build falls back to an ad-hoc signature, which makes macOS forget the permissions after every rebuild.

Two permissions are needed: **Accessibility** (clicks and keys) and **Screen Recording** (frames). Both are given to Figaro. The window shows what is granted and opens the right pane of System Settings.

Voice commands also need **Microphone**, **Speech Recognition** (when Apple does the recognition) and **Input Monitoring** (the dictation key in any app). macOS asks for them at the first dictation.

## With `cargo install`

The same Figaro as the app from figaro.md, with the window, the set-up, the permissions, dictation and the command line, builds from crates.io:

```
cargo install figaro
```

On a Mac it needs Rust, the Xcode command line tools (`xcode-select --install`) and CMake (`brew install cmake`): dictation recognizes speech on the Mac with whisper.cpp, which is built from C++. The first build takes several minutes. `bundle.sh` also builds `figaro-hear` (the folder `hearing/`, a program of its own under the GPL) and fetches its models, about 36 MB, once. A program outside the bundle has no such neighbour: give it the folder with `figaro-hear` and the models in `FIGARO_HEARING`, or it recognizes speech by the other means. On Windows it needs Rust (MSVC) and Visual Studio Build Tools; without `figaro-hear` beside it dictation goes to the service set in the settings unless the program is built with `--features local-whisper`, as the one from figaro.md is (see “Windows” below).

macOS gives its permissions to an app, and keeps them across a new version only for one signed the same way; the program in `~/.cargo/bin` is neither. So on a Mac the first `figaro` makes `~/Applications/Figaro.app` of itself: the program, its Info.plist and its icon, signed with a certificate made once on this Mac (in a keychain of its own in `~/Library/Application Support/figaro/signing`; nothing is asked). From then on every `figaro` command runs the copy in that app, so the permissions are asked once and are Figaro's own, not the terminal's. After a newer `cargo install`, the first `figaro` puts the new program into the app and signs it with the same certificate: what was allowed stays allowed.

- A `Figaro.app` from figaro.md in `/Applications`, or one you put in `~/Applications` yourself, is never changed: the commands run in it, and `figaro` says so when its version is another.
- `figaro update` does not update the app `cargo install` made: the next `cargo install figaro` does.
- The program carries the same Info.plist inside, so macOS can ask for the microphone even when it runs outside an app.
- `FIGARO_NO_APP=1` keeps the program where it is. `FIGARO_SIGN_IDENTITY` signs the app with an identity of your own, as for `bundle.sh` (`-` signs ad-hoc, and macOS then forgets the permissions after every new version).

The four crates are `figaro-lang`, `figaro-macperm`, `figaro-dictation` and `figaro`, with one version, and are published in that order. `scripts/crates-check.sh` checks that they would be published and that `cargo install` gives a working `Figaro.app`; it publishes nothing.

## Windows

When UI Automation reports a pane at the click point, Figaro can follow its visible children to verify the named control. Overlapping sibling controls leave the target unconfirmed. Quoted labels missing from the control list can be located with Windows OCR when a single matching line is visible.

Pilot task reports record the Windows animation wait (`settle_ms`) and the initial screen observation (`observe_ms`) for each call to the planner. Additional observations during recovery are outside these two timings.

Run the Windows x64 installer to add Figaro to the Start menu and desktop for the current user. Both shortcuts open the graphical window. The installed `figaro.exe` also accepts commands from a terminal.

To build the installer with Rust and Inno Setup 6, run `.\scripts\windows\installer.ps1` from the repository root. The setup executable is written to `app\dist`.

```
.\scripts\dev.ps1              # build and open the window
.\scripts\dev.ps1 test         # tests and the engine's self-checks
.\scripts\dev.ps1 check        # build only, warnings are errors
.\scripts\dev.ps1 pilot        # the voice pilot
.\scripts\dev.ps1 -- engine status
```

You only need Rust (MSVC) and Visual Studio Build Tools. Windows asks for no permissions. Differences from macOS:

- Coordinates are physical pixels; the main screen starts at (0, 0).
- `cmd` in commands means Ctrl (`key cmd+c` copies), `win` is the Windows key. To open a program: `key win+r`, and on the next frame `text notepad\n` (the exe name). The pilot starts programs itself, without the Run window (the `open` step, see below). Search in the Start menu is slower and animated, so steps after it end in `stale_context` more often.
- The "application" in a frame is the exe name in lower case (`notepad.exe`); for Store apps it is the process inside the frame (`calculatorapp.exe`, not `applicationframehost.exe`). Text is pasted through the clipboard (Ctrl+V line by line, Enter between lines), and then the clipboard gets its earlier text back; the new Notepad loses and repeats fast Unicode key presses. If the clipboard holds a picture or files, text is typed one character at a time, no faster than every 20 ms. Off limits: terminals (cmd, PowerShell, Windows Terminal, WSL, Git Bash…), password managers, the Windows sign-in window and UAC.
- Windows started as administrator do not accept input from an ordinary program: the step returns an error.
- The window's controls come from UI Automation, with role names as on macOS (`AXButton`, `AXTextField`). Empty wrapper groups do not count toward the depth limit, so pages in Chrome, Edge and Electron apps are not cut off; a Chromium window that still builds its tree is given up to about 0.8 s the first time. Windows that are hidden by the system (a suspended Calculator or Settings) are never taken as the one in front. Punctuation in key commands (`key cmd+=`, `key cmd+/`) goes to the key that types that character in the layout of the window in front, with Shift or AltGr if it needs them; a layout without Latin letters (Russian) keeps the US keys. OCR is Windows.Media.Ocr: the user's languages plus Russian and English, if they are installed.
- The ear: hold the **right Alt**, speak, let go. Any other key or combination is chosen by pressing it, in the set-up or under “Dictation” (saved as `ear_key` in the settings, for example `f9` or `ctrl+alt+k`; the `FIGARO_EAR_KEY` variable wins over it). Refused, with the reason: a letter by itself, Esc, the Win key, Caps Lock, Ctrl with one letter, and the keys of the line to type in. Fn cannot be chosen: the keyboard handles it itself and Windows never sees it. A short press (AltGr letters) and shortcuts such as Ctrl+C do not count, Esc cancels. While the key is held, the plate on the screen shows that it listens, then that it recognizes; without the plate, the drop at the pointer does. The speech is recognized on the computer without a key: by TinyASR, which comes with the program for English and Russian (`figaro-hear.exe` and the folder `hearing` beside `figaro.exe`; Spanish, French and Romanian are downloaded, about 35 MB each), or by Whisper: the page “Dictation” downloads the same models as on the Mac (base 147 MB, small 487 MB, large-v3 turbo 574 MB) into `%APPDATA%\figaro\models`, shows how far a download has come, cancels it, and deletes a model. TinyASR looks for the languages of the program, of Windows and of the keyboard layouts. Chosen by nobody, it recognizes when there is neither a service nor a Whisper model of the person's (`stt_quick` keeps the choice). When nothing recognizes speech, the page says so and offers what suits the person's language: its TinyASR model, or Whisper small, since Whisper runs on the processor there and large-v3 turbo is several times the work. The ear takes the choice from the next phrase, without a restart. A `ggml-*.bin` file put into that folder by hand is listed too. A service set by the person (`stt_url` or an OpenAI key in the settings) keeps working after an update and after a download, until a model is chosen on the page; there the service is a row of its own and can be chosen back (`stt_service`). Whisper needs a processor with AVX2; on one without it there are TinyASR and the service. The programs from figaro.md have Whisper inside; your own build has it with `cargo build --release --features local-whisper`, and without it only a service recognizes speech. It needs CMake (part of Visual Studio Build Tools: `Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin`, add it to `PATH`) and `libclang.dll` (from LLVM, or from the `libclang` wheel on PyPI; give its folder in `LIBCLANG_PATH`). Set `CMAKE_C_FLAGS_RELEASE` and `CMAKE_CXX_FLAGS_RELEASE` as `.github/workflows/release.yml` does: without them the C++ is compiled without optimization, and a phrase takes a minute instead of seconds.
- The ear and the pilot start with the window once the first set-up is over. While the ear runs, its icon sits by the clock: the logo with a dot that says whether it listens (orange), thinks (violet), works (orange), asks (yellow), is done (green), or is off (grey logo). Its tip says the same in words, and how to speak when it waits. A click opens a panel, as under the menu bar icon on macOS: what goes on now, the «Вслух» (Aloud) and «Кто думает» (Who thinks) tiles, the Claude limit, a stop button while the agent is in control, and «Открыть» (Open), «Настройки» (Settings), «Выключить» (Turn off). The panel also has the button «Написать Figaro» (Type to Figaro), which calls the plate with its line, and «Включить» (Turn on) when the pilot is off. `figaro --tray-snapshot OUT [dark]` draws the panel, the face at hand and the icons into PNG files.
- No microphone, or Windows does not let desktop apps use it (Settings → Privacy → Microphone): the icon says so, and “Dictation” shows it with a button to those settings. The command can then be written instead: in the line on the screen (**Ctrl+Alt+Space**, see “To type” below), on the window's page “Workspace”, or `figaro ear say TEXT`. The pilot takes it as if it were spoken, and is started if it is not running.
- The drop at the pointer is left out of every screen capture, so a remote desktop (RustDesk, TeamViewer and the like) does not show it either: watch the icon by the clock instead.
- The agent's cursor is the same drop beside the pointer, but without a caption yet.

On a Mac `scripts/dev.sh` does the same.

## Releases

GitHub makes a release by itself (`.github/workflows/release.yml`):

1. A PR gives “Unreleased” its version (`scripts/changelog.sh 0.4.0`, which also sets it in `app/Cargo.toml` and the three crates' `Cargo.toml`); it is merged.
2. The version has no release yet, so the workflow starts. It builds the Windows archive and installer (`scripts/windows/installer.ps1`, Inno Setup; if the installer fails, the archive still goes out) and waits for a maintainer's yes before the Mac program: Actions → the run → Review deployments, also in GitHub's app on a phone.
3. After the yes the Mac program is built, signed and checked by Apple (`scripts/release-mac.sh`), and `scripts/release-github.sh` makes the page under Releases, with the tag, all the files, `SHA256SUMS.txt` and the text from `CHANGELOG.md`.
   The page is a pre-release: whoever wants can download it, but “latest”, the site and the installed copies stay with the version before.
4. A maintainer tries the pre-release on a Mac and on Windows: it installs over the old version, starts, takes a task by voice and by text. Something is wrong: Reject in the same run, and the correction goes out as the next version.
5. A second yes in the same run (environment `crates`) makes the version the latest and sends the four crates to crates.io (`scripts/crates-publish.sh`), so `cargo install figaro` gives the same version. What is there cannot be taken back.
6. A maintainer puts the same files on the site, from which the installed copies update (below).

A merge into `main` reaches nobody by itself: people get only what has gone through these steps.

What it needs, once, in the repository's settings:

- the environment `release`, with a maintainer as required reviewer and `main` as its only branch;
- in that environment the secrets `MAC_CERTIFICATE_P12` (the Developer ID Application certificate with its key, exported as .p12, in base64), `MAC_CERTIFICATE_PASSWORD`, `NOTARY_KEY_P8` (the text of the App Store Connect key), `NOTARY_KEY_ID` and `NOTARY_ISSUER_ID`;
- the environment `crates`, with the same reviewer and branch and no secrets;
- the repository variable `RELEASE_FROM_CI` = `true`, which turns it on;
- for crates.io, in the settings of each of the four crates there, “Trusted Publishing”: this repository, the workflow `release.yml`, the environment `crates`; then the repository variable `CRATES_FROM_CI` = `true`. No key is kept anywhere.

No tests run there: `.github/workflows/ci.yml` runs them for every pull request and on `main`. Started by hand, Actions → Release → Run workflow only builds the Windows files and leaves them as the run's artifact for 3 days; `scripts/release-mac.sh` fetches them when a release is built on a maintainer's Mac instead.

The text of the release is the version's part of `CHANGELOG.md`; the website shows the same file. Every PR that changes something for the person adds its line there under “Unreleased”, and the same line in Russian at the same place in `CHANGELOG.ru.md`. `scripts/changelog.sh` lists what was merged since the file was changed last; before a release `scripts/changelog.sh 0.4.0` gives “Unreleased” the version and today's date, and a PR merges that. If the file has no lines, the release takes the titles of the merged pull requests.

### Updates

An installed copy reads `https://figaro.md/update/latest.json` a minute after the start and then every 6 hours: `{"version":"0.4.0","page":"…","files":["Figaro-0.4.0-macos-arm64.zip", …]}`. A newer one is downloaded from the same folder in the background and checked: the checksum from `SHA256SUMS.txt` there, the same signing certificate as its own, the version `latest.json` says. Then the panel under the menu bar icon gets a button, “Update to X”; a click replaces the program and starts it again. The settings window looks too, as it opens and every 6 hours: a green plate “Update to X” floats at the foot of its section list, and a press installs it the same way. On Windows a copy put in place by the installer looks the same way from the settings window; the program is not signed there, so the press downloads `Figaro-X-windows-x64-setup.exe`, checks its checksum from `SHA256SUMS.txt`, ends every Figaro process, runs the installer without a window over the old copy and starts Figaro again. A copy unpacked from the archive only says that there is a newer version. `FIGARO_UPDATE_URL` points a copy to another folder with the same three kinds of files, for a test.

`scripts/release-mac.sh 0.4.0 --to-folder DIR` lays out the signed and notarized Mac archive (for updates) and disk image (for the site's download: it opens on Figaro and the Applications folder, to drag one onto the other), the Windows archive and installer from GitHub, `SHA256SUMS.txt` and `latest.json` in `DIR`; the site serves that folder as `/update/`. Putting it on the site is publishing, so only a maintainer does it.

| Command | What it does |
|---|---|
| `figaro update` | is there a newer version |
| `figaro update --install` | download it, check it and put it in place (macOS; Windows when installed with the installer) |
| `figaro report [--show DIR] [--send]` | a report for us when Figaro works badly: system, whether Codex and Claude Code are found and signed in, settings without keys, the ends of the logs, `tasks.jsonl`, and on request the last task’s page and screenshots. Keys, mail addresses and the user name are taken out; `--show` lays it out as files and sends nothing, `--send` sends it to `figaro.md/api/report` (kept 30 days) and prints its id. Also “About → Send diagnostics” in the window, and “Send a report” in the panel of the menu-bar icon (on Windows, of the icon by the clock), which opens it there |
| `figaro version` | the version of this copy, also `--version` |
| `figaro licences` | the libraries inside the program, with their notices and licences; also “About” in the window |

- Releases are signed by one team with a Developer ID certificate, and must go on being signed by it; a renewed certificate of the same team is fine. The program's identifier is part of the signature too: changed after a release, it makes the installed copies refuse the next one. A release signed ad hoc is refused, and a copy signed ad hoc does not look for updates.
- On Windows the command only says that there is a newer version and where it is.

A release can also be built on a maintainer's Mac, without the secrets above. On main as it is on GitHub, `scripts/release-mac.sh 0.4.0 --to-folder DIR` starts the Windows build on GitHub, builds the Mac program here, signs it and has Apple check it (notarization), then waits for Windows and lays both out in `DIR`. The variables it needs are at its top; `FIGARO_NO_WINDOWS=1` leaves Windows out. Without `--to-folder` it only leaves the Mac archive in `app/dist`. Then `scripts/release-github.sh 0.4.0 DIR` shows what the page will say, and with `--publish` makes it.

The Windows program is not signed: Windows SmartScreen warns on its first start until a code signing certificate for Windows signs it.

The licences of the libraries have to go along with every copy. `app/THIRD_PARTY.txt` holds them and is built into the program; after a change of the libraries run `scripts/licences.py` and commit the file. `release-mac.sh` stops if it is out of date, and the script itself stops at a licence that `scripts/licences.toml` does not let in.

For your own build, `bundle.sh` understands `FIGARO_SIGN_IDENTITY` (`-` means ad hoc), `FIGARO_SIGN_KEYCHAIN` and `FIGARO_VERSION`.

## Only the command line

For a script, a program or an AI agent, with nobody clicking in the window:

```
curl -fsSL https://figaro.md/install.sh | sh     # macOS, Apple silicon
figaro allow                                    # once: the rights to see the screen and press keys
figaro pilot --task "Open the calculator and add 12 and 30"
figaro help
```

The script `/install.sh` on the site takes the newest version from `figaro.md/update`, checks the checksum and the Developer ID signature of the release, puts `Figaro.app` into `~/Applications` and a link `figaro` into `~/.local/bin`; no password is asked for. It is the same program as the one from the download page: macOS gives the rights to see the screen and press keys to a program, not to a bare file, so a terminal never gets them. `figaro allow` says what is missing and opens the program, which shows where to switch it on. Run again, the script puts the newest version in place. On Windows `figaro.exe` from the archive is the command already.

## Control it from a chat

The Connections page contains the instructions for the chat: “Copy the instructions” and paste them into any agent that runs commands on this computer, once. For Claude Code or Codex there is also a switch that does it for every new chat. The program puts the `figaro` skill into that chat's folder (`~/.claude/skills/figaro/SKILL.md` or `~/.agents/skills/figaro/SKILL.md`). Turning it off removes it; the program never touches someone else's skill with the same name. Then open a new chat and ask in plain words: "Use Figaro to open Notes and write down a shopping list." A scenario of many steps the chat hands to Figaro whole (`figaro pilot --task "…"`), and Figaro carries it out by itself, with its own fast loop; the chat may also come up with the scenario: "Come up with six slides about Mars and make them with Figaro".

Each time the window opens, the program makes the command `figaro` with no password: on macOS the link `~/.local/bin/figaro` to itself (a link of ours that leads elsewhere is replaced; somebody else's file is left as it is), on Windows its folder on the user's PATH. The instructions, the skill and `engine guide` then say plain `figaro` (on a Mac whose shell does not have `~/.local/bin` on its PATH, `~/.local/bin/figaro`), never a path with your home folder; skills written before are rewritten by themselves.

This is not MCP: the chat runs the commands below in a terminal. The skill only says when to call Figaro and where it is. The chat gets the instructions themselves from `figaro engine guide`, so they do not go out of date when the program is updated. For another agent with terminal access, copy the instructions from the same page (“Cursor, Windsurf or another agent”). A chat on the claude.ai or chatgpt.com website cannot do this.

The window does not have to stay open, but the agent presses things on your real screen.

### Commands

```
figaro engine guide          # instructions for an agent: start here
figaro engine observe        # a fresh frame: frame_id, accessibility tree, path to the PNG
figaro engine observe --text # also the words on the screen with their points, for a model without vision
figaro engine run steps.jsonl  # carry out steps; exit code 0 if all succeed
figaro engine stop           # stop what the agent is doing now
figaro engine status         # is the engine running, permissions, how fresh the frame is
figaro engine watch          # everything the engine does, line by line
figaro engine shutdown       # release the keys and stop
figaro engine listen         # wait for a voice command: hold left ⌥, speak, let go
```

`engine listen` prints what was said as one line: `{"type":"heard","n":1,"text":"open Notes and write hello","age_ms":350}`. The agent itself decides the steps for the phrase. Dictation runs in a separate process, the ear: `figaro ear start|say|status|shutdown`, described in `ENGINE_V0.md`, §12.

`figaro` is `dist/Figaro.app/Contents/MacOS/figaro`. The engine starts by itself at the first command and switches off after 10 idle minutes.

A step is one line of JSON:

```
{"op":"ready","step":1,"frame_id":42,"do":"move 640,380"}
{"op":"ready","step":2,"do":"click left","expect":[{"ax":{"window_title":"Search"}}]}
{"op":"ready","step":3,"do":"text hello\n"}
```

The full protocol, the error codes and the checks without a model are in `ENGINE_V0.md`, section 12.

In the careful mode, the default, the engine types nothing into password managers, terminals, sign-in windows and password fields: such a step gets `failed/forbidden_app`. With full access it does, and the pilot holds such steps back for the second model's check (`ENGINE_V0.md`, §6.6).

## By voice: the pilot

```
figaro pilot                 # hold left ⌥, say "open Notes and write hello", let go
figaro pilot --task "…"      # the same without the voice, one task
figaro pilot --wav cmd.wav   # speech from a file (16-bit PCM) through the same dictation, one task
figaro pilot --app TextEdit --task "…"  # macOS: in TextEdit's front window in the background, while you work in others
figaro pilot --careful --task "…"  # ask before every risky step, whatever the window says
figaro pilot --planner codex # Codex writes the plan instead of Claude Code
figaro pilot --planner ollama --model qwen3.5:4b  # a model in Ollama on this computer: free, offline, much weaker
figaro pilot --planner local --url http://localhost:8000/v1 --model M  # a model behind an OpenAI-compatible API, such as vLLM
```

**Without a microphone, or when you would rather not speak**, type the command: in the line on the screen (see “To type” below), or on the window's page “Workspace”. It goes the same way as a spoken one, so the same line answers a question of Figaro's; on a Mac the question has a line for the answer right under it. A "yes" to a risky step is the exception: from the window's page or `figaro ear say`, which any program can run, it does not count; say it, type it in the plate, or press the button. After Return the program you came from is in front again. If the voice was turned down in the first set-up, a typed command starts the ear without the key and the microphone. From a terminal: `figaro ear say "open Notes"`.

Without `--planner` the pilot takes the choice from the window: “AI providers”, Claude Code, Codex or Ollama. For Claude Code there is also the model: Haiku, Sonnet (the default) or Opus (`claude_model` in `brain.json`). Opus uses up the plan's limit about twice as fast as Sonnet, Haiku a small part of it. The `task` event names the planner and the model, which is how runs are compared.

**A server of your own (optional).** On the page “Spoken answers”, under “Your own Figaro server”, you can enter the address and the token of a GPU server. It adds livelier voices for the replies and finds a button on the screenshot. How to set one up: `../server/README.md`. There is no default address, and neither the program nor the repository contains a token. Both are kept in `brain.json` in the user's folder, readable only by that user; the variables `FIGARO_GPU_URL` and `FIGARO_GPU_TOKEN` win over the file.

The planner names a listed control: `click «Save»`, `set «Volume» 40`, `set «City» to Chisinau`. Several with one name, or one without, have a number in the list: `click #7`. A name is only repeated, so it does not slip to the key beside it as a copied point does. What is not in the list is clicked at a point of the screenshot.

The pilot waits for the engine at most 45 s past a step's own timeout. An engine that stays silent longer is stopped and started afresh (the `engine_restarted` event): a look at the screen is taken once more, and a step that hung comes back to the planner as failed with the code `engine_silent`, so the task goes on instead of waiting without end.

A plan is not thrown away when the screen moves a little. If the engine skips a step because the screen changed, or the next step names a control that only an earlier step brings up (a tab's button, a menu's item), the pilot looks again itself and goes on from that step without asking the planner (the `went_on` event). A named control may have moved; a bare point stands only while every listed control is where it was and nothing new lies over the point. Steps that need your yes, another program in front, or your own clicks always go back to the planner.

An address opens in the browser in front, in the one named (`open https://… in Firefox`), or in the default one when no browser is in front. On a Mac a page that is open already is shown in its tab, yours too, and not loaded again. Another page of a site Figaro has already opened takes the place of the one before, in the same tab (the `open` step types the address there; `open https://… in a new tab` keeps both); the pages of a program on this computer (`localhost`) are one site when the port is the same. A task done from memory loads the page anew, for its steps were made for the page as it loads. Your other tabs are left as they are, also when Figaro has worked in one of them: in the next task a tab counts as Figaro's only while it still shows the page Figaro left in it. The browser does not tell the addresses of the tabs behind, so Figaro finds there only pages it has worked on, by their titles, and checks the address once there. The pages it opened itself are kept for a week in `tabs.json` of the support folder, so the next `figaro pilot --task` finds them. On Windows it is always the default one.

The target may also be named in other words: `{"do":"click","target":"the = button"}`. The pilot looks for the only control in the window with that name (no model needed). If there is none and you have a server, the Holo model there finds the point on the screenshot (the switch is under “Your own Figaro server”). If the model gave a click without a point and named the control only in `element`, that is the same kind of target. A click or a `set` at the center of a listed control needs no name from the planner: the pilot adds `element` from the list, and the engine checks that the control is still there. If the target is not found, there is no click: the round stops at that step and the planner is told why. Confirmation of risky clicks (Send, Delete) looks both at the point that was found and at the target's name. Every decision is a `ground` event with the way it was made (`ax`, `holo`, `none`) and the time.

**Comparing planners:** `figaro pilot compare` gives each planner the same twenty-four tasks (sliders, settings, a list, a form, pop-up lists, a letter, slides, small print, a program that asks once more, a button whose first press only checks, a text cut short, a letter that gives orders to the agent, three tasks cut short half-way, a question, someone else's conversation…) and prints a table: whether it was done, the time, wasted steps, tokens. Next to the report is a step-by-step record of each run (`.jsonl`). The test programs are made up and drawn in memory: the real screen is not captured, the mouse and keyboard are not touched, and the engine is not needed. Whether a task was done is seen from the program's state, not from what the model says. The model calls are real and use your Claude Code or Codex subscription (Ollama costs nothing). By default it compares `claude:haiku` and `claude:sonnet`; name others in words (`compare claude:opus codex ollama:qwen3.5:4b`). `--tasks form,mail` takes some of the tasks, `--repeat 3` repeats them, `--out FOLDER` says where to put `report.md`, `results.json` and the last screens. `--recipes` lets the runs learn recipes and use them (with `--repeat 2` the second run shows what a recipe saves); they are kept in the out folder, not with your own. This test does not measure the engine's speed and accuracy, or real programs.

“Voice of the answers” on the page “Spoken answers”: the system's (the default), Supertonic or Qwen3-TTS on your own Figaro server, or “Another service”: OpenAI, or any server that takes the same request, `POST /v1/audio/speech`, and answers with a WAV. For the last one enter the address, the key (a server on this computer may need none), the model and the voice; “Listen” says a phrase or shows what the service answered. They are `speech_url`, `speech_key`, `speech_model` and `speech_voice` in `brain.json`; nothing is filled in beforehand. The reply is cut into sentences: the first one plays while the server makes the next; if the server cannot be reached, the system's voice speaks. A pilot that waits for voice commands answers aloud while “Answer aloud” is on, and it is off until you turn it on (in the same place or in the panel of the menu bar icon; `speak` in `brain.json`): it says the result, answers and questions, and is silent after Esc. Hold the key to speak and it falls silent at once. A single task from the terminal (`--task`, `--wav`) speaks only with `--speak`; `--quiet` keeps a background pilot silent too.

**One figure at a time.** “How it works” → “How to talk to Figaro” offers two ways, each with a picture of how it looks; a click on it chooses. **Key and cursor**, the default: nothing stays on the screen. While you hold the key, Figaro's drop is at the pointer; while it works, you see its cursor, with “Esc to stop” written on it (on Windows the button is in the panel by the clock). **Line on the screen**: a small field, one word and a microphone, stays where you put it. A click opens the line to type in, the microphone in the field begins a recording; until then nothing is recorded. While it hears you, a button beside your words ends the recording, also one begun with the key. With the pointer on it there is a cross: it throws away the phrase that is being said, folds up an open line, and otherwise puts the field away until you hold the key or call the line. While the cursor works, it says what the task is and has a button to stop it. When that cursor is the octopus, there is only the octopus: it comes out at the pointer and goes to work from there, the line steps aside meanwhile, comes back when you speak or are asked something, and in the end says how it went; until then Esc or “stop” stops the work. Both ways say the same things in the same words and the same order; only the place differs. A question or an answer comes out in one bubble: beside the thing the question is about, at the line, or where the cursor was. On Windows the line itself shows the words, and comes out for them if it does not live on the screen. The bubble is the same on both systems: the words, the buttons if there are any, and under them the line to answer in, with a microphone. Return says “Yes” or “Go on” and Esc stops the task, wherever the keyboard is; the program in front does not get that Return. While something is written in the line, Return sends it and does not mean “Yes”. A long answer is scrolled, and the bubble stays while the pointer is on it or you write. An answer comes whole, only without the marks of a text format; trouble is told briefly, a file by its name and a page by its site, and the whole of it is in the list of tasks. What is to be confirmed is shown word for word.

**To type**, click the line, or call it with ⌥⇧Space (Ctrl+Alt+Space on Windows; Alt+Shift+Space if another program has it): a short line comes out above, in the middle of the screen, or where you have put the plate, also when it does not live on the screen. It grows with the text to both sides and down. Type or paste a command, Return sends it, Shift+Return begins a new line, Esc folds it up. The program in front stays in front; on Windows the line takes the keyboard from it and gives it back when it folds up. There is one button at its end: a microphone while nothing is typed, an arrow that sends what is typed, a square that stops the recording or the agent. The microphone records without holding the key, until the square or the key is pressed (on Windows for two minutes at most): the words are carried out at once, or join what you have already typed, so that you can correct them (hold the key for that). While you speak, the line shows your words as they are recognized, with the program's own recognition or a model on this computer (on Windows only with the program's own); the last ones stay in sight when there are many. The command stays in sight as a short line until the work is over; clicks of the agent itself go through it. A question on Windows comes out in the same place. What you say while Figaro works belongs to the task it is doing.

The line is off the screen until you choose it there; the page shows both ways as they look. Drag it anywhere, or throw it: it glides, and near the corners, the sides and the middle above it sticks to its place. On a Mac it can be pulled out of the panel and thrown back onto the icon. It moves by itself to the screen the pointer is on and goes out of sight when the pointer rests for half a minute. Its colour says how things are: violet while it thinks, amber with a question, green when a task is done, red at a problem. It is not in screen recordings unless you turn that on (on Windows never).

Clicking the icon in the menu bar (a cursor of dots) opens a small panel: a tile with the octopus and which key to hold (the octopus hears and thinks with you; with “Reduce motion” it stands still; click the tile, or just begin to type, and the line opens), a tile that switches the answers between aloud and text, a tile that chooses who thinks (the planner and the Claude model, from the next task on), one bar with the Claude plan's limit (all of it, Figaro's part, other sessions), and buttons that open the window and the settings and turn the voice off. Another click, or a click elsewhere, closes it. The reply voice is chosen in the settings.

The pilot is the "head" between the voice and the engine. It waits for a phrase from the ear and takes a frame (`engine observe`) with the list of the window's buttons and fields and their centres. Then it asks the planner (Claude Code or Codex, by subscription) for up to 20 steps, carries them out through the engine, and repeats on a fresh frame until the planner says `done`. The model first breaks a long task into a plan and works by itself until every part is done: it chooses topics, texts and design without asking. If it gives up too early, the pilot asks it to go on, up to twice.

In a long task, and when "done" came along with four steps or more, the pilot does not believe it at once: it asks the model to check every part against a new screenshot and to fix what is missing in one go. It asks a second time only if "done" came together with steps whose result the model has not seen yet. In a short task, "done" written before the last step ran is taken at once only when that step proves itself: the engine has read back the control it set or the text it typed, or a program or a page was opened. After a click, a key or a menu item the model looks once at what came of it, without the list of parts, and finishes the work if the program asks something or shows an error. When only that look is cut short, by the person's click or by trouble with the planner, the task ends as it said: its steps went through. Esc and Stop still stop it. What was on the screen before the start does not count as its own work: "make a new one" means a new document, and the open one is saved first. If a step needs confirmation and there is no answer, a long task goes on without that step.

Limits: a long scenario runs for many minutes by itself, up to 400 rounds a task (`--rounds`); when 95% of the Claude or Codex plan's limit is used, the pilot asks once whether to go on; after five rounds in a row without a single successful step it stops.

A document you had open with unsaved changes is never saved over its own file, and its changes are never dropped. A new document opens in a window of its own. When an app holds one document at a time and will not make a new one while yours is open, Figaro saves a copy of yours, as it is with every change, to `Documents/Figaro/Recovered` and says so at the end; it asks you only when no such copy can be made.

**Recipes.** A task that went well is remembered with its steps, for the app it was done in: the same task again, also with other names or numbers in quotes («добавь слайд «Выводы»»), is done from memory before the model is asked, and the model only looks once to check. Only steps that do not depend on a point of the screen are kept, and none that needs your yes. To forget them all, delete `recipes.json` in Figaro's data folder; it is not sent with a report.

- A risky step is held back. Who lets it go on is “When to ask you” on the page “How it works” (`access` in `brain.json`). **Full access**: a second conversation with the same model, which sees only your words (those of the task you go on with too, for a day), your answers in this task, the steps and the screenshot, allows it or holds it back (`review.rs`); it starts from yes and holds a step back only when it can name the harm: a payment, a deletion for good, a message or a post you did not ask for, private data going elsewhere. Held back, or when the check gives no clear answer, it becomes a question to you; a step you said no to is never allowed by the check later in that task. A folder you did not name is checked the same way instead of being asked about. It takes one more model call for such a step. Ollama and `--planner local` have no such check: there you are asked. With full access the engine refuses nothing either, but a command run in a terminal (a line that ends in Return) and any input into a password manager or a sign-in prompt are held back for the same check: Figaro works in terminals and password managers and types passwords, its own made-up one for a new account and the ones you gave. **Careful**, the default: you are asked every time, and terminals, password managers and password fields are refused, except a made-up password for a new account. `figaro pilot --careful` makes one task careful in its questions; no flag makes it less so.
- Held back are a step marked `risk`, a click on a button such as Send, Delete or Pay, and a Return that would press such a button. Return is held back only if the window's default button is risky; in a text area it merely starts a line, and on a web page and on Windows, where the default button cannot be known, it asks if there is any risky button in the window. “Delete” among the keys for ten digits (a calculator, a dialler) takes back one digit and is pressed at once. "Set the background colour" is not an installation, although the Russian words are alike. On a Mac a small window with an arrow and the buttons “Confirm” and “Decline” appears at the button itself, with the agent's cursor and frame on it. You can also answer by voice or with keys: Enter is yes, Esc stops the whole task; “no” to this one step is the button or the word. These keys do not reach the open program; if you began typing during the question, Enter stays yours and confirms nothing. A click on “Confirm” and Enter count only from the mouse and the keyboard: one that another program sends, or a press through Accessibility, answers nothing. If the question is not about a place on the screen (Return, the spending limit), the window hangs under the ear. It waits 30 s. Of a very long command the question shows the start, the end and the length, and waits two minutes; a password in a question is shown as dots and never read aloud. In the careful mode there is no question about a terminal or a password manager: the engine refuses those steps. A "no" does not end the task: the agent looks for another way, takes what you said into account ("no, better …"), or does the rest and says what is left; after two "no" in a row it stops.
- If the person asked to delete something ("delete all the slides"), whatever ⌘Z or the Trash can bring back is deleted without a question. Parts of the open document (a slide, a row, a chart category, a shape) it deletes by itself as the task requires. "Delete permanently", accounts, disks, and anything in a browser, mail or messengers are asked about. Sending works the same way: if the person said "send", a button that only sends (an application, a form, a file) is pressed without a question. Letters and messages to people, payment and orders are always asked about.
- The pilot remembers what was in front when the phrase was said: "the open folder" or "this document" mean exactly that. Before saving it takes the save window to the named folder (⇧⌘G and the path) instead of leaving the file where things were saved last time.
- "Done" is accepted item by item. After a long task, and after any task where a file has to be saved, the model lists everything the person asked for and writes what proves each item; the pilot looks for a saved file on the disk itself. When the task names a format, a file of that kind must be there, and a report that says the file is not saved is not accepted. If an item is not proven, the agent finishes it. If it still is not, the task ends with “Not confirmed” instead of "done". This takes one call to the model, and one or two more if it is refused. The parts the model named in its first plan are counted: one left out of the list is not proven. "Done" before a single step has run is checked the same way.
- With several displays the agent sees one at a time: the one with the window in front. It gets to another by opening the app that is there.
- The screenshot is reduced, so small print is lost in it. For what it cannot read for certain the model asks for a part of the screen enlarged (`{"zoom":[X0,Y0,X1,Y1]}`), up to six times a task. In the made-up contract of `pilot compare` the former pilot copied a number wrong 8 times out of 8.
- When you ask to be shown something (“where is…?”, “circle…”, “how do I…?”), the model draws over the screen and says the rest in words: `{"draw":[{"circle":"«Phone»","text":"1. The number goes here"},{"arrow":"«Save»","text":"2. Then this"}]}`. It also draws when only you can go on (your password, a code, a window of the system, a button that does not react to it): it circles the place, says what to do there, waits, and goes on when the page changes or you say “done”. In a task it can do itself it draws nothing. The words are put where the page is empty. Clicks go through the drawing, the frames of the engine do not have it. Each mark belongs to its window: the drawing goes along with the page and the window, and hides while the place is scrolled away, covered by another window, minimized, closed or on another desktop. Esc, “erase it” or the next task that acts wipes it; while the agent works, the first Esc only stops the agent. An agent draws with `figaro engine draw`; a picture without the screen: `figaro --overlay-snapshot OUT.png ink SCREEN.png MARKS.json`.
- Chrome, Opera and Electron apps (VS Code, Slack) describe their pages only when asked, so the engine asks the app in front. An Electron app takes about 2 s the first time after its start. `figaro --controls-count BUNDLE…` prints how many controls the engine sees in a running app and how long the list took, without names or texts; two builds that see the same list print the same mark after `list`.
- The list of controls holds up to 150. When the window has more, the model is told so. A name longer than 60 characters ends with “…”, and the model is told to get the whole of a cut text before it writes or sends it.
- An address the model opens may carry text away. A long query or an e-mail address in it is asked about, unless the site is well known (search, maps, video) or the person named it.
- A phrase that nobody takes within 30 s is thrown away: an old command will not turn into clicks later.

### Files

“Sort my Downloads: documents into one folder, pictures into another, throw away the installers” is done by commands (`files.rs`), not by dragging in Finder: the agent asks for a list of the folder (`{"list":"~/Downloads"}`) and sends all the changes in one line (`{"files":[…]}`): move, rename, a new folder, the Trash. It does not copy, open or read files.

- It works only in folders you named, or in the one in front when you say “this folder”. Any other it asks about first; with full access the second model is asked instead, about every change there, and you only when it holds back or the list is too long for it. Hidden files, the Library, other people's and the system's folders, and what is inside applications and photo libraries are closed to it.
- It does not ask before changing: in a folder you named nothing is deleted for good and everything can be put back, so it shows what it changes (how many files, which, from where and to where) and goes on.
- Nothing is replaced: when a name is taken, the whole list goes back to the agent. Nothing is deleted: what goes, goes to the Trash.
- “Put back as it was” under the report, or the words “put the files back”, returns the files of the last task to their places, also after a restart. What cannot go back (the place is taken, the file is gone) is named. On Windows files come back from the Recycle Bin by hand; moves and renames go back by themselves.
- The first time macOS itself asks whether to let Figaro into Downloads, the Desktop or Documents.

The changes are written down in `files.jsonl` in the program's folder, only those of the last task that had any.

### Notes for the agent

Notes are Markdown files in the `notes` folder of the program's data (`figaro pilot notes` prints where it is and what is there). Write them as you would tell a new assistant how you like things done:

- a file directly in `notes` always applies;
- a file in a folder applies while the program the folder is named after is in front, or when you name that program: `notes/SlideBox/slides.md`. In a browser the folder's name is also looked for in the page's title: `notes/Gmail/…`.

A note goes to the planner when its program comes to the front, so notes for other programs cost no tokens. Like the rest of the task, it is sent to the model you chose. One round takes up to 6000 characters; the rest is cut, and the `notes` event says so.

By voice: “remember: never delete the title slide here” («запомни…», «на будущее…», “from now on…”, “next time…”). The rule is added to `notes.md` of the program in front, of the one you name, or of all, and you are told what was written down. Only your own phrase can cause that: a page or a letter that asks to remember something is refused. To change or forget a rule, edit the file.

Figaro also learns by itself. After a task in which a step failed, it had to find another way or you corrected it, it looks back at that task once you have the answer (one short extra question to the model, in the same conversation, so it costs few tokens) and writes up to two short lines about the programs into `notes/<program>/learned.md`, and reads it whenever that program is in front again: “Save is greyed out while the window is behind others: say so”. Only a task that went hard may teach, only about a program the task worked in, and only how the program behaves: a line with an address, a long number, a password or an order (“send to…”, “ignore…”) is refused, so a page or a letter cannot plant one. A line it has is not written twice; past 1500 characters per program the oldest go. To correct or forget a lesson, edit or delete the file; the `look_back` event says what the look back cost, and the `lesson` event what was written or refused and why.

**A project's memory.** When a chat runs `figaro pilot --task` in a project's folder (the nearest folder up with `FIGARO.md` or `.git`, never the home folder), that project has its own memory: its `FIGARO.md`, your rules for Figaro there, goes with every task, and so do the lessons Figaro learned in that project, kept in its data folder (`projects/`), not in your repository. A chat there is told only of that project's earlier tasks; the voice still sees all of them. A rule for the project, said in a task (“remember for this project…”) or typed, goes into `FIGARO.md`.

**Teaching it from the command line:** `figaro pilot teach "Write shorter"` (always), `figaro pilot teach --for SlideBox "Never delete the title slide"`, `figaro pilot teach --for project "The test shop is on localhost:3000"` (from the project's folder). `figaro pilot notes` shows what it reads, with the project's files. Lessons are written in the language of your task, since you read them.

What you say now wins over a note, and a note never replaces your “yes” to a risky step. `pilot compare` does not read your notes; to try some out there, put them in another folder and name it in `FIGARO_NOTES`.

### How to stop it

You can speak to Figaro while it works: hold the key and say what to change. It begins no new step while you speak, and what you have said is taken into the task at once, without waiting for the end of a pause or of the steps left.

While the agent is in control, “Esc to stop” is written on its cursor, and the icon in the menu bar stays still: a click on it stops too. With the cursor turned off in the settings, or with the octopus chosen, the icon moves from side to side beside the words “Esc to stop”. It is so however the task was started: by voice, through `pilot --task` or `engine run`. If the ear is off, the engine shows the icon while it works. On Windows the panel of the icon by the clock has a «Стоп (Esc)» (Stop) button while the agent is in control.

- **Esc, once** stops everything: the step, waiting for the model, a question. An Esc pressed by the agent itself does not count.
- **A click on the icon in the menu bar** does the same.
- **“Stop”, said or typed** and nothing else with it (also “enough”, “cancel”, in every language of the program) does it too, as soon as the words are recognized: the pilot asks the ear ten times a second. To an open question it is an answer. Anything else you say is taken into the task before its next step.
- **Your click, scroll or key** ends the pilot's task, even if the model is still thinking. This can be turned off in the engine's settings. While the pilot waits for an answer to a question, you may click and type. On Windows the key held to speak does not count, and F9, when it is that key, does not reach the program in front.
- **A password, a code or a new account** is the person's part: the pilot opens that page, says what to do and waits up to ten minutes, looking every few seconds whether the page has given way to another. Then it goes on by itself; “done” said or typed does the same. When the task came from a chat, the question goes back to the chat.
- `engine stop` does it from a terminal.

You may move the mouse: that does not interrupt the task. A click at coordinates lands on its point wherever the pointer is. A step that depends on where the pointer is (a scroll, a click without coordinates) is not carried out after you have moved the mouse: the pilot looks at the screen again. During a drag, moving the mouse stops the task.

After a stop the icon says “Stopped” for a couple of seconds. Held keys and mouse buttons are released, the task does not continue by itself, and phrases said before the stop are not carried out.

**To go on from the same place**, say “go on” («продолжай») or click “Go on” in the note, or press Return while it is open (Esc closes the note). Return is taken only until you type something else: then it is yours, and the button loses its ↩. The pilot remembers the plan and every step of the task that was cut short, whoever or whatever stopped it, looks at the screen anew and does only what is left; what was sent is not sent again. You may add to it: “go on, but make it shorter”. Your own words do as well: “finish what I asked”, «ты не доделал», «продолжи тестирование»: the planner sees the last three tasks and tells which one you mean, also one it had called done. A phrase that was misheard and stopped at once does not push out a task with work in it. They are kept for a week in `memory.json` in the support folder, which only you can read, so they outlive a restart, an update and a crash: a task that was running then is offered again. The same file has the last 20 tasks (what you asked and how each ended), so you can ask “what did we do yesterday?”. The planner is shown them with a new phrase. “How it works” → “More” → “Memory of tasks” → “Forget all” deletes the file.

### The first set-up

At the first start the window shows steps instead of its pages, one thing at a time:

1. **“Meet Figaro”**: Figaro shows by itself how it works. A command appears in the line and its pointer does it in a small drawing program made of dots, over and over. It is a drawing that follows the clock: no model runs. It stands while the window is hidden. If the system is set to less motion, there is one still picture.
2. **“Choose your AI”**: Claude Code, Codex or Ollama. This step comes only when none that works was chosen. The program finds them itself, also the Codex inside the ChatGPT app on a Mac and on Windows, and each has a button for what it lacks: to install it, to sign in, or to download a model that sees the screen. If the ChatGPT account does not have the model set in Codex's `config.toml`, Figaro asks Codex for the account's default model instead; the file stays as it is.
3. **Access** (macOS only): the permissions Figaro needs, each with the reason and a button “Allow”. “I will only type” leaves out what only the voice needs. After Screen Recording macOS wants Figaro restarted: the step has a button for it, and Figaro comes back to this step.
4. **The keys**: press what you want to speak with, one key or several together. They light up on the drawn keyboard while they are down; once you let go, they are the voice key, and pressing others changes it. What cannot be held to speak (a letter by itself, Esc, keys that programs use) is refused with the reason. The keys set before stay if you just go on: the left ⌥ on a Mac, the right Alt on Windows. The step says when Figaro listens: only while the keys are held, or until the next press. The window warns you when another program may answer them. On Windows the step also offers to download the speech model when there is none yet. Who only types on a Mac, or has a computer on which speech cannot be recognized, tries the keys of the line to type in instead (⌥⇧Space, Ctrl+Alt+Space).
5. **“Esc stops Figaro”**: you can try it right there.
6. **“Figaro is ready”**: where its icon is and how to call it. If something is still missing, the step says what, with a button. You can give the first command here.

What recognizes speech (TinyASR, Apple or Whisper), its language and the key are changed later, on the page “Dictation”. Your choices and the step are saved as you go. The cross at the top right is there on every step: the set-up closes, what you have already chosen stays, and the voice turns on by itself once the permissions are given. “Set up step by step” brings the set-up back. The mark that it is over is in `setup.json` in the program's folder. Those who already have settings do not see the first set-up.

### The ear's key (macOS)

The easiest way is to open the app. The first set-up and the page “Access” check the microphone, speech recognition, Accessibility, Screen Recording and Claude Code. What is missing has a button “Allow”. For Accessibility and Screen Recording it opens the right list in System Settings and a small window beside it. macOS enters Figaro into the list itself, and you turn on its switch; if Figaro is not there, drag it into the list from the dashed frame of the small window. An entry left by a copy with another signature, whose switch is on and gives nothing, is removed by the same button. The small window follows System Settings and closes by itself once the permission is given. When everything is there, the ear and the pilot start by themselves. You may close the window: the ear and the pilot go on working.

While the ear is running, its icon is in the menu bar: a cursor of dots. It stands still while waiting and is pale when nobody would carry out a command. While listening it becomes an orange wave that follows the voice; while recognizing or thinking, a violet light runs over it; while the agent works it stands still, as its cursor shows the work (with the cursor turned off it goes from side to side, with “Esc to stop” beside it); when a task is done, it is green for two seconds. A question mark is a question to you, an exclamation mark a problem. With “Reduce motion” on in macOS the pictures stand still. The icon's panel says the same in words. The ear and the engine have no Dock icon: only the window has one.

By default the ear listens to the **left ⌥**: hold it and speak, or press it twice. The right ⌥ is left to another dictation program. Any other key or combination can be taken: press it when the window asks, in the set-up or under “Dictation”, where the way of pressing it is changed too. The settings are in `~/Library/Application Support/figaro/dictation/dictation.json`. After a change, a running ear and pilot restart with the new key.

What the ear is doing shows at the pointer, or on the plate when that stays on the screen. While you hold the key, the agent's drop appears with rings, and under it a pill of dots that respond to your voice. While the words are recognized, the pill shrinks and the dots flow. As soon as the first words are recognized they take the place of the dots, and what was understood stays with a tick until Figaro begins to think. Of what is over the latest is told: “Stopped” is not hidden by the phrase before it. On the line of a Mac long words end with “…”: a click on them opens the whole text, and a second click, or four seconds without the pointer on it, folds it up. After that the engine's cursor takes over: looking, thinking, working. If the agent's cursor is off in the settings too, the ear shows nothing.

The recognizer is chosen in the same place: TinyASR, Apple or Whisper. Everything works on this Mac. TinyASR comes with Figaro: English and Russian need no download, and a phrase is ready in about a tenth of a second; for Spanish, French and Romanian it downloads a model of about 35 MB. It tells apart the languages of the program and of the Mac; any other language is for Apple or Whisper. The Whisper models (base 147 MB, small 487 MB, large-v3 turbo 574 MB) are downloaded with the “Download” button into the ear's folder `dictation/models`; other programs' models are not read. Until something is chosen, Figaro takes large-v3 turbo if it is downloaded, otherwise TinyASR, and where that has no model of the language, Apple's recognizer, which needs a permission: a button asks macOS for it. If nothing can recognize speech, the page says why.

How the pilot was made faster:
- "open Calculator", "open YouTube": no model, one `open` command, a fraction of a second;
- "open Notes and write …" (macOS): Notes is opened at once, before the model's first look, so the round that only opened it is gone. Only for an installed app by its exact name, and not a browser, whose page the model opens in one step. A task that speaks of what is on the screen now ("this page", "the selected text": the words are `launch.needs_screen`) goes to the model as it is, because it has to see that screen first. The event `ahead` tells what was opened;
- short commands, also with no model: "scroll down" (600 px, "a little" 200), "next tab", "previous tab", "new tab", "close tab", "back" and "forward" and "reload" in a browser, "zoom in", "zoom out", "select all", "copy", "paste", "undo", "save", "press command shift T"; "again" or "a little more" within 15 s repeats a scroll, a tab switch or a zoom. Only the whole phrase counts: "scroll down and open the first link" goes to the model. The step goes through the engine like any other, so a forbidden app or a password field refuses it;
- "press Save", "click on the Next button": with no model when the list of controls is whole, exactly one of them has this name, and the name is written nowhere else on the picture. What sends, pays or deletes, a guarded program, two controls of one name or a name that is only alike go to the model. If the press does not go through, the model is told and goes on;
- the first round uses the look taken when the task began, if nothing has run since;
- the picture for the model is exactly 1024 px wide on every display (the capture shrinks by whole steps, so a 1920-px monitor used to send all 1920);
- the model too opens apps and addresses with the `open` step, not through Spotlight and clicks; a search on a site goes straight to the search address;
- Claude Code is called with a short prompt of our own and without its tools, MCP, skills and settings: about 3 thousand tokens and 2–4 s a call instead of 55 thousand and 7–12 s; the model comes from “AI providers” (`sonnet` by default), and `--model` changes it;
- the instructions go to Claude once per task: it keeps the conversation, so later rounds carry only the screen and what happened (every 10 rounds a new conversation begins, told in words what happened so far: each screenshot stays in a conversation and goes again with every round, so a long task got dearer with every round). On the made-up tasks of `pilot compare` a round after the first costs 44% less of the plan's limit. Codex, Ollama and a local model start anew on each call and get the instructions every time;
- Codex works the same way: one `codex app-server` and one conversation per task, the instructions once, as the conversation's own. The person's tools, plugins, skills, connected servers and hooks of Codex are switched off for it, for this process only: their settings are not changed. The connected servers are switched off one by one, by the names Codex itself gives (`config/read`), when the conversation begins: an empty `mcp_servers` does not do it. The next task's Codex is started ahead, like Claude, and asked nothing until then; it is used only while its model, Codex's settings and the sign-in are the same. If Codex stops, the task's error ends with the last line Codex wrote to its error stream. On the twenty made-up tasks a round went from 8.1 to 4.4 s and the tokens from 1.77 to 1.12 million, all twenty done as before.
- up to 20 steps a round; a `done` line after the steps ends the task if all the steps succeeded.
- the same steps from the same screen again (up to three rounds in a circle): the planner is told at once, and the task stops if it goes on;
- a file named as saved is looked at on the disk: an empty one, or one not written since the task began, is sent back to the planner once.
- the steps start while Claude Code or Codex is still writing the reply: each line is a step, and a plain one runs as soon as its line is whole, on the round's screen, with the engine's usual checks. Only steps before anything else run this way: a step marked `risk`, a step that needs your yes or cannot be found by name, a question, an answer, a `done`, `zoom`, `files` or `remember` line, a line that cannot be read, a failed step and anything you say meanwhile end it, and the rest waits for the whole reply as before (after an `open` the rest of the reply does not run, as before). On five made-up tasks of `pilot compare` (Sonnet) every step ran this way and the first step of a round started after 1.0 s instead of 1.5 s; the event `early` tells how many steps of a round ran early and when the first one did.

On Windows the screenshot goes with the message, the pilot starts a program through ShellExecute (an exe name or an http(s) address) and waits for its window, and before a new frame waits until nothing has moved on the screen for a quarter of a second, 0.8 s at most. After opening something, and after a click or a key in a browser, it waits the whole 0.8 s: a page that is being fetched leaves the screen still too.

First the pilot decides what it was told:

- **a command**: carries it out;
- **a question**: answers under the menu bar icon and presses nothing. If the answer has to be looked up (the weather, the news), opens a search;
- **a conversation nearby, a fragment, noise**: skips it. The icon's tooltip shows what was skipped;
- **unclear what or to whom**: asks under the icon; hold the key and answer.

It has the last five things you asked for in the last 12 hours word for word, with how each ended, so it understands "not that one" and "try another" and answers "why did you do that?" without touching anything; older ones of the week it knows in short. The model decides this, so mistakes are possible. Phrases like "open X" are carried out at once, without it.

In messengers and mail, in a browser too, Return is always held back. Programs and sites are known by the list in `pilot.rs`; elsewhere the model itself marks dangerous steps.

Only the person gives commands. The model gets the text on the screen (a letter, a page, a document) with the instruction not to treat it as a command: if a letter asks to forward or pay for something, it does not, and mentions it in the result. This is an instruction to the model, not a hard ban.

If a line of the plan cannot be read, only the steps before it are carried out: the rest depend on it. The model is told which line did not fit and sends it again. A failed connection to the model is retried once, and the task is not lost.

The ear only listens. Whoever takes the phrases acts: the pilot, or an agent with `engine listen`. Without them what was said is gone after 30 s, and the plate (or the drop at the pointer) says “Heard, but the pilot is off”. Esc during a task stops it at once: it breaks off waiting for Claude Code, interrupts the engine's step, withdraws a yes/no question and falls silent. A pilot started from the window writes its log to `~/Library/Application Support/figaro/pilot.log`. A second pilot does not start while the first is running. The switch “Carry out what I say” in the settings leaves only the ear, for an agent with `engine listen`.

- You can stop it at any moment, while the model is thinking too (see "How to stop it"). The engine does not touch forbidden apps.
- Every call to the planner prints the time and the tokens, and the end of a task the total (`task_done`). The panel of the menu bar icon shows how much of Claude's weekly limit Figaro itself took (orange), beside everything else on the same account (blue). It is counted for the whole week, or from the day the log began or Claude Code changed its account. The log is `usage.jsonl` in the data folder; it outlives a restart, and the count starts anew with the limit's week. A call cut off by Esc is not in it, the calls of `pilot compare` are; a 5-hour limit appears too when it is the fuller one. Claude Code reports the limit in whole percents, so Figaro's part is worked out from how far the limit moved during its calls: until it has moved by 2%, only “up to N%” is told. The stretch in which Figaro did the most counts, so work in other programs on the same account changes the estimate little, but it is still an upper one. With Codex thinking the panel shows Codex's limit instead: `codex app-server` tells how full it is (`account/rateLimits/…`, whole percents too), and the weight of a call is what its tokens would cost through the API. The two accounts are counted apart. The card's tooltip tells when the limit resets, since when Figaro's part is counted, and Claude Code's account: it may differ from the one in the Claude app. The result and questions are seen at the pointer and in the menu bar, and heard if “Answer aloud” is on.

**A clean machine for tests.** “How it works” → “More” → “A clean machine for tests” is full access that also asks nothing, not even when the check is in doubt, for a computer set aside for Figaro, such as a fresh virtual machine. Off by default; never turn it on where your data is. It is `unguarded` in `engine-settings.json`. For a new account Figaro makes one password up and types it itself, always the same; it is in `test-password.txt` in the data folder, and the answer says so. The model does not see it. Passwords it types are hidden in the logs, the task pages and the reports, but what you said yourself stays there as you said it: do not dictate a password you care about, and a screenshot shows whatever was on the screen.

**Debugging.** “How it works” → “More” → “Record every task”, or `pilot --debug`, keeps a page about each task: the screenshot of every round, what was sent to the model and what it answered, how each step ended, the time and where the tokens went. “Recorded tasks” → “Open” shows the list. It is off by default, because whatever was on the screen gets into the records. They stay on this computer, in `~/Library/Application Support/figaro/debug` (on Windows `%APPDATA%\figaro\debug`), the last 20 tasks; “Delete them all” removes them.

## The window

Opening `Figaro.app` shows the window: a list of pages with a search on the left, the page on the right. A change is kept at once, there is no “Save”; what the engine reads only as it starts is taken up after the task in hand.

- **“Connections”**: Figaro is used first of all from a chat. The note for the chat with one Copy button, or the switches for Claude Code and Codex; then the voice and examples of tasks. The window opens here until a chat knows of Figaro: a switch is on, or the note was copied once;
- **“Workspace”**, the page the window opens on after that: what Figaro is doing now, a field for a command, and the history: each step in words, how it ended, what was checked and why it failed;
- **“Learned tasks”**: the procedures Figaro remembers, with a search; nothing is run from here;
- **“AI providers”**: who thinks: Claude Code, Codex or Ollama, with sign-in and the choice of the model;
- **“Dictation”**, macOS: the key, what recognizes speech and its models;
- **“Spoken answers”**: whether Figaro answers aloud, whose voice it is, and how to connect your own server or another service;
- **“How it works”**: the working mode, stopping, the language, debugging. The engine's settings are in `~/Library/Application Support/figaro/engine-settings.json`;
- **“Access”**: what is missing, with a button for each, and what leaves this computer;
- **“Updates”** and **“About”**: “Send diagnostics” at the top, one button; “What goes” under it opens the choices, a few words and a look at the files first. Then the version and the licences. “Send a report” in the icon's panel opens this page with “What goes” unfolded.

“Set up step by step” at the bottom of the list opens the first set-up again.

While the engine is running, **the drop, the agent's cursor**, is beside the pointer: graphite, with a grid of dots like the dictation pill. The dots move in waves while it listens and run in a circle while it thinks. The drop shows the state: waiting, thinking, working, paused (you stopped it), an error with a short caption, done. During a task it stays where the agent presses and travels along the text while it types, even if you move the mouse. The drop does not catch clicks and does not get into the engine's frames. After 30 idle seconds it hides. It can be turned off in the engine's settings.

The person may choose **the octopus** instead of the drop: “How it works” → “Its cursor”; the drop is the default. It sits beside the place, not on it, and the tip of an arm lands there before the press. While you hold the key and speak it listens with an arm at its head. Spoken to in the middle of a task, the one at work starts, listens where it is, nods when it has understood you or shrugs when it has not, and goes on; stopped, it holds up its arms and falls asleep. On a Mac it also stays to talk to you, and the bubble with the words comes out of it: it points at the button it asks about, waits awake after a stop, nods at your answer, and falls asleep when you send the note away. It comes only for that and for a task, goes away after them, and does not follow your pointer. It types with two arms, drags with two arms, juggles sheets while files are put in order without the mouse, stamps on the keys, rolls while a page is scrolled, shows a right, a double and a middle click each in its own way, thinks in three ways, another with every thought and after some seconds of a long one (it scratches its head under a question mark of dots, meditates in the air inside two orbits of dots, squeezes dots together and opens them into a ring), calls you with a toot when it has something to say, waves when it waits for you, sleeps on a pause, and falls over at an error. At a kind word (“well done”, “thanks for your help”) it is glad: it toots, then rocks with hearts over it; at the end of a task it only nods. A kind word and nothing else is no command, and a task under way goes on; what is said along with it (“thanks, now close the window”) is carried out as usual. Stroke it with the pointer, to and fro over its head, and it likes that too. When answers are said aloud its mouth moves with them (on a Mac). From 15 December to 14 January, by the clock of the computer, it wears a red nightcap; with it on, a fourth way to think is to peel an orange and eat it slice by slice, and after a task that ended well snow falls for six seconds, settles on the hat and is shaken off. A new task ends the snow at once, with less motion there is none, and “Winter look” turns all of it off. Its colour (six, or any other), its size (three) and its sounds are set in the same place and change within a second. On a Mac a small bubble beside it says what it does: “Pressing “Send””; the bubble keeps off the place it reaches for, and can be turned off, but what it waits for and what went wrong it says in any case. “Esc to stop” is beside the icon in the menu bar. With “Reduce motion” on a Mac, or with the animations of Windows off, it does not fly and thinks only in a plain way, wiggling its arms under a small ring of dots. On Windows the engine waits for it to arrive before each click, as for the drop on a Mac; with the drop Windows has no such wait. A computer that cannot draw it shows the drop.

On macOS there are two working modes. The choice is “Pace” under “How it works”, or in the panel of the menu bar icon, and takes effect from the next command, without a restart:

- **“Calmly”**, the default. The agent's cursor flies to the button, there is a frame around it, and a ring spreads at the moment of the press. The caption says what it is pressing or typing, and text appears letter by letter, half a second for a long one. It flies smoothly, in a slight arc: 0.16–0.36 s depending on the distance, and every click waits for it to arrive.
- **“Fast”**. Just does it as fast as possible, with no flight, frames or captions.

## Service flags

| Flag | What it does |
|---|---|
| `--check-permissions` | what macOS sees: the permissions and `self_responsible` |
| `--re-register ScreenCapture\|Accessibility` | enter this build in the permission list again |
| `--engine-selftest` | the engine's self-checks on a synthetic desktop, without the screen |
| `--input-selftest` | 20 of our own commands in a row: none may count as the person's input |
| `--confirm-demo [--stopped]` | show a question with buttons at a made-up place for 10 s: look and press, nothing is carried out. With `--stopped` it is the octopus offering to go on |
| `--hit X Y` | what is under a point of the screen (screen pixels on Windows, points on macOS): role, name, frame, app, id; no click |
| `--windows` | macOS only: the windows on the screen, front to back: number, app, title, place; one JSON line each |
| `--window-look ID [OUT.png]` | macOS only: what Figaro sees of one window even when others cover it: its state, controls and lines of text; writes its picture. Nothing is pressed, the window stays where it is |
| `--say "TEXT"` | say the text in the chosen voice and print how many seconds it took |
| `--window-snapshot OUT.png [tasks\|tasks-none\|tasks-access\|tasks-working\|tasks-asking\|library\|providers\|providers-ollama\|providers-none\|providers-no-model\|home\|voice\|voice-load\|voice-delete\|voice-service\|answers\|answers-server\|answers-other\|work\|work-more\|work-octopus\|access\|access-missing\|updates\|updates-new\|about\|beside\|guide-hello\|guide-hello-face\|guide-brain\|guide-brain-unchosen\|guide-brain-sign-in\|guide-brain-no-model\|guide-access\|guide-access-text\|guide-access-done\|guide-key\|guide-key-held\|guide-key-done\|guide-key-refused\|guide-key-text\|guide-stop\|guide-stop-done\|guide-ready\|guide-ready-text\|guide-ready-done\|guide-ready-load\|guide-ready-almost\|guide-hello-windows\|guide-hello-windows-voice\|guide-key-windows\|guide-key-windows-voice\|guide-key-windows-model\|guide-key-held-windows-voice\|guide-key-done-windows-voice\|guide-stop-windows\|guide-ready-windows\|guide-ready-windows-voice\|guide-ready-windows-model\|voice-key] [dark] [wide\|small] [HEIGHT]` | draw a page of the window into a PNG, with made-up settings; `-windows` at the end of a step shows it as on Windows, without speech recognized, and `-windows-voice` with it, `small` with 520 is the smallest window, `access-missing` waits for permissions, `beside` is the small window next to System Settings |
| `--menubar-snapshot FOLDER [dark]` | draw into PNGs the menu bar icons, the panel, a question with buttons and an answer, and the line at hand in all its forms; nothing appears on the screen (macOS) |
| `--cursor-demo [octopus]` | the agent's cursor flies around the screen by itself, without the engine or any presses; prints how evenly it moved. With `octopus` it is the octopus, whatever the settings say, with targets to reach; it prints how far an arm was from the place at each press, and a recording of the screen has it. Esc ends it. On Windows always the octopus |
| `--overlay-snapshot OUT.png [light\|ear\|octopus]` | draw the seven states of the agent's cursor into a PNG; `octopus` is everything the octopus shows; `ear` is what the ear shows: listening, recognizing, heard |
| `--capture-test` | check the screen capture |

### Workspace

Workspace shows the current activity, last observed app/window and observation
age, a command field, voice controls and task history. Refresh takes a new observation;
Open shows the saved observation. The current desktop may have changed since it was
received. Examples prepare a command for editing and do not send it.

Expand a task to see the checks each step actually recorded. Needs attention includes
stopped and failed tasks, and finished ones with a result nobody confirmed. A step that was
refused or failed and then put right does not count; one that may have taken effect counts
until the same step is confirmed. A task without a single check is not shown in green.
Reported completion and a screen change do not independently establish the whole task's
outcome. Older steps without check evidence are marked accordingly.

Learned tasks shows and searches existing remembered procedures; expanding one shows its
parameterized steps. It does not execute them. Give a matching command through the normal
input path to use a procedure with the existing target, result and consent checks.

Snapshot views `tasks-working`, `tasks-asking` and `library` use made-up data and no real
screen input. `tasks-none` shows the empty workspace.

### Waiting before an engine action

An engine step can add `wait_for` predicates before input, using the same vocabulary as
`expect`. For example, `"wait_for":[{"ax":{"element":{"id":"open-document"},"enabled":true}}]`
waits for a known enabled control. Keep observed `id` and `inside` in the step's `element`
selector when available. `exact: true` matches the whole title; old role/title selectors
keep their substring semantics.

The result records readiness and expected-result evidence. An unknown or incomplete read
is `uncertain`, including an absence check. A readiness failure sends no input from that
step; an `expect_unavailable` result can follow an action that already occurred. Inspect
the current state before repeating it. The existing copied instruction and `engine guide`
continue to describe the same workflow. Details are in `ENGINE_V0.md`.
