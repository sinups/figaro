# Figaro: how it is built

The work is split into three levels:

| Level | Who | What it does |
|---|---|---|
| **P**, the planner | Claude, Codex or another agent | Looks at a frame and decides which steps to take |
| **V**, vision | A local vision model (planned) | Finds the target on the current frame |
| **R**, reflexes | The Rust engine, this program | Carries out the steps, keeps the frame fresh and checks the result without a model |

Why not a model for every step: each look at the screen costs seconds and tokens, and most steps can be planned in a row and checked without a model.

## 1. Processes

```
 agent (P) ── figaro engine observe|run|stop ──┐
                                                    ▼
 window (egui) ── engine watch ──► background engine (engine serve) ──► mouse, keyboard (CGEvent)
                                   unix socket 0600                 ◄── screen (CGDisplay), AX, OCR
```

- **The background engine** (`engine/daemon.rs`) is one process per login session.
  - It keeps the state between calls: the history of frames, noise masks, held keys, protection from repeats.
  - It starts by itself at the first command and switches off after N minutes without `observe` and `run`. While it runs, macOS shows the screen recording icon.
- **The CLI** (`engine observe|run|stop|status|watch|shutdown`) is a thin client. It needs no permissions of its own. If the client disappears in the middle of a run, the run stops.
- **The ear** (`ear.rs`, `ear serve`) is the background dictation process on its own socket, `ear.sock`. It watches the key in any app, recognizes speech on this Mac (`crates/dictation`) and gives the phrase to the first `engine listen`. It does not capture the screen, so it can run all the time. While the key is still held and the speaker has been quiet for 400 ms (against the room's own noise level, followed all the time), the crate already recognizes what was said by then, only with the engines on the Mac and never correcting it with a model; when the key is let go and only the room was heard after that pause, that text is the phrase, otherwise it is thrown away and the whole recording is recognized (`session/early.rs`). The ear's log tells for every phrase how long it took from letting go to the text and whether the early text was used. The engine does not know about it: the voice reaches the engine only through an agent. While the ear listens and recognizes, the plate shows it if it stays on the screen; otherwise the agent's drop at the pointer does, with the dictation indicator from `crates/dictation` under it (the same window as the engine's cursor, `overlay/mac.rs`, one level higher). For this the ear's main thread belongs to the window, and a separate thread listens on the socket. The engine and the ear are started from the bundle, so macOS takes them for the app itself, and opening it from Finder, the Dock or with `open` comes to them. In answer they show the window: raise the open one or start a new one. The bundle has `LSUIElement`, so only the window has a Dock icon (`enter_dock`). The ear icon in the menu bar (`overlay/menubar.rs`) lives in the same loop as the drop and is there exactly while the ear runs. To type, its panel calls the face (`hand::call`); the words go into the same queue as the spoken ones (`ear::say` from the window and the CLI). On Windows the ear's main thread runs the icon by the clock and its panel (`overlay/tray.rs`: `Shell_NotifyIcon` on a thread of its own, the panel a cpui window), a thread runs the drop at the pointer while the key is held and the face at hand is off (`overlay/win.rs`, `run_with`), and another listens on the socket. What is held to speak is whatever the person pressed when asked, in the set-up or under “Dictation”: modifiers, a key, or both (`holdkey.rs`, on both systems; `Capture` takes what was down together once it is let go). It is kept as `ear_key` in the settings (`right_alt`, `ctrl+alt+k`); the ear reads it again every second, and does not listen while the person is choosing. An ordinary key in it is kept from the program in front (`desktop::talk_key`). A command can also be written: the ear's `say` request (`figaro ear say TEXT`, the line on Workspace, the face's line) puts it into the same queue as a spoken one, and the pilot cannot tell them apart.
- **The pilot** (`pilot.rs`, `figaro pilot`) is the "head" for the voice: a phrase from the ear → a frame with the list of the window's controls → a plan from Claude Code or Codex → steps through the engine → a fresh frame, until the task is done. It presses nothing itself: it is only a client of the ear and the engine. The model's first answer decides what the phrase is: a command (`do`), a question (`answer`), not for us (`ignore`) or unclear (`ask`, answered by voice or in text). Claude gets the rules once, as the system prompt, and the screenshot with every request, so it has no tools and most of a request comes from its cache. Its reply is read as it is written (`--include-partial-messages`; for Codex the `item/agentMessage/delta` notifications): a plain step whose line is whole goes to the engine at once, alone, with the round's `frame_id`, as long as every line before it was such a step or the plan, it is found on the frame and nothing in the steps so far needs a yes (`Early` in `pilot.rs`). The first line that does not pass ends this for the round; when the reply is whole, the round carries out the rest as before and judges the round as one. The steps after an `open` go on in the same round once its program is in front: they are found on its window as it is then, so only controls by name, keys, text and a scroll to some words may follow, never a point or a number (`go_on_after_open`). A `look` between two steps takes a picture that comes with the next request, for what is only to be read on the way. A control the list has under `beyond`, further along the page, is brought into view by itself when a step names it. A list of what was asked and where it is seen comes with “done”; if it covers the plan, no separate check follows. The last tasks go into the request. The first round also says where the person's mouse pointer is, for «this» and «here». A phrase that is only a short command (`instant.rs`: «прокрути вниз», «следующая вкладка», «скопируй», «нажми command shift T», «ещё» within 15 s) is one engine step with no planner at all, like «открой» and «закрой». Answers and questions are shown by a popover at the ear icon (`overlay/menubar.rs`, `pilot::note`). Risky steps, and Return in messengers and mail, wait for a spoken "yes". One pilot per user (`pilot.lock`). The window (`home.rs`) starts the ear and the pilot itself when all the permissions and the planner are there, and restarts an ear from another build.
- **The window** (`win/`, egui) carries nothing out itself: it subscribes to `engine watch`. So it shows what any agent does. The shared module `activity.rs` works out how the state looks.
- **The agent's cursor** (`overlay/`) is a drop beside the pointer. The engine starts it, so it is seen however the engine was started: from the CLI, the window or an agent.
  - On macOS a process of its own draws it (`engine cursor`), which follows `engine watch` and ends with the engine. While a screenshot is taken, macOS lets no other thread of the same process touch a window: drawn by the engine, the drop stood still and then jumped after the pointer. With the octopus chosen that process shows nothing and the engine draws it: only there is it known where the octopus is and how long it will fly. Drawing and asking the system for its windows take turns there (`desktop::drawing`), or each waits for the other.
  - The engine's main thread runs the same AppKit loop (Accessory policy, no Dock icon) for the icon in the menu bar. The socket is served by a separate thread.
  - The overlay window is borderless and transparent. Clicks pass through it, it is above all windows and is on every desktop.
  - Recordings of the screen do not show it, unless the person turns that on to film the program at work (`recorded` in `engine-settings.json`; the engine and the ear look at it every second). The engine's frames never do: while something of ours lies over the screen (the drop, the frame, the panel, a question), `desktop::picture` puts the frame together from all the other windows. This was checked by the pixels: a frame and an ordinary capture taken while the overlay was on the screen. On Windows every capture skips the drop and the plate (`WDA_EXCLUDEFROMCAPTURE`) until the person turns `recorded` on; then `unfilmed_win.rs` takes the engine's frames through the Magnification API, which leaves out the windows it is told to. With several displays that API is not reliable: there only the engine's cursor is recorded, and it is hidden for the moment of each frame, so it blinks in the recording.
  - Our own rasterizer draws the drop (`overlay/draw.rs`, distance fields) into a layer's CGImage. The caption is a native NSTextField.
  - The octopus (`overlay/octo/`) is another look, `cursor` in `engine-settings.json`, with `cursor_color`, `cursor_size`, `cursor_sounds`, `cursor_words` and `cursor_winter`; whoever draws the cursor looks at them every second. `sim.rs` moves it and touches nothing of the system, so its tests need no screen: an arm is on the place at the press, the place is not hidden, all of it stays on the screen. `think.rs` holds the ways it thinks (`Thought`): for each one where its dots are, how the body leans and looks, and what the arms do at a moment; another way is another arm of its matches and needs no change in the shaders. `hat.rs` is the winter hat (it sits on the head as if fixed to it, only its tail lags), `snow.rs` the snow after a task: where each flake is depends only on how long ago the task ended (`Activity::fulfilled`), so the octopus of the engine and that of the ear show the same snow, and when the ear's comes out to tell something the engine's leaves (`octo::mac::seat::stamp`). `octo::festive` says when it is winter. `paint.rs` says what is to be drawn; on a Mac `metal.rs` with `octo.metal` draws it into a layer (a compute program that is told which arms each square of 16 pixels may hold: it takes far less memory and time than looking at all of them everywhere), on Windows `dx.rs` with `octo.wgsl` draws a picture for a layered window (DirectX 12 through wgpu; without a graphics card the system's software renderer). The two shaders say the same and are changed together. On a Mac an octopus nobody has seen for 20 s is let go with its hold on the graphics card, and made anew when it is needed. `sound.rs` makes the sounds. What the agent does comes to it as an `Act` (`octo::Step::of`; in the ear, while the key is held, `octo::Step::hears`), with whether it is called for at all; another character takes the same acts. If it cannot be drawn, the drop is shown.
  - The state comes from the same events as `engine watch`, through the shared `activity.rs`. The phases: waiting, thinking, working, paused, error (about 3 s, with text), done (about 1.5 s). After 30 idle seconds the drop hides.
  - Two modes, `mode` in `engine-settings.json`: `cursor` and `helper`. The engine reads it before every `run`.
  - In `cursor` mode the engine sends its watchers a `show` event (ENGINE_V0.md). There is one cursor: the real pointer goes to the place of the click, also of a press through Accessibility, and the drop stays at it. On the way (`Executor::slide`, `overlay/flight.rs`) the pointer is put from place to place without mouse events, so nothing lights up or opens under it; the program learns of it at the target. Only with one window in the background (`--app`), where the pointer is the person's, the drop flies by itself with an arrow of its own (`Glide`). Frames follow the clock at the screen's rate while the drop moves; `--cursor-demo` shows how evenly it moves.
  - The frame around the target is a separate window (`Frame`), left out of the engine's frames in the same way.
  - In `helper` mode there is no `show` event: the drop follows the pointer, and a ring spreads at the place of the click.
  - On Windows there is no show with the flight and the frame yet.
  - The `overlay` setting turns it off.
- **The drawing** (`overlay/ink.rs`) is what the agent draws for the person. `sketch.rs` makes marks of the planner's line, `engine draw` turns them into points of the desktop and refuses when the screen has changed under them, `lay` places the words where the picture has the fewest edges, `Canvas` paints stroke by stroke. The letters are strokes of our own (`letters.txt`), so the words are written as by a pen in every language of the program. Each piece has a small click-through window (`ink_mac.rs`, `ink_win.rs`) that the overlay's loop keeps in step with the sheet, also when the `overlay` setting is off. `follow.rs` compares the engine's frames with the one the drawing was made on: the page's scroll and the window's move shift the drawing, and when the place is not found it hides instead of pointing at something else.

## 2. The engine

The details are in `ENGINE_V0.md`. In short:

- Every command has a `frame_id`: the frame it was decided on. If the screen near the target has changed since that frame, the step is refused as `stale_context`.
- After actions that change the interface, the engine waits for the screen to settle. `expect` is checked through AX and OCR (Vision).
- Checks without a model:
  - `no_effect`: nothing changed;
  - `repeated_no_effect`: protection from repeats;
  - the text in a field is checked through AX;
  - an unexpected window or app: `dialog_appeared`, `app_changed`.
- Forbidden targets: the engine sends no input to password managers, terminals, sign-in windows and password fields (`forbidden_app`). The list is `forbidden.rs`, shared with the old loop. It holds only in the careful mode, the default (`forbidden::open`): full access lifts it, and “A clean machine for tests” (`unguarded`) lifts the pilot's questions as well. Details: `ENGINE_V0.md`, §6.6.
- The engine marks its own events, so it tells its own Esc, mouse and keys from the person's input.
- Stopping is in one place, `engine/guard.rs`: who is in control and whether the person stopped it. An engine thread polls the input every 15 ms. The pilot holds a `task` connection for the whole task, so the guard works while the model is thinking too, and the pilot learns of a stop at once. If the engine hangs, the pilot itself sees Esc during a task. A spoken stop comes through the ear: its `status` tells in `calls_off` that such a phrase waits, and the pilot stops itself and sends the engine `stop`.
- “Esc to stop” is written on the agent's cursor (`overlay/mac.rs`), and the icon in the menu bar (`overlay/menubar.rs`) is its button; it moves and says the words itself only when the cursor is turned off.
- One figure at a time: `overlay::Yields` takes the engine's cursor away whenever something is told to the person. A `Note` comes out in a bubble (`menubar::note_view`), at the place `Pet::place` names: the plate, if it stays on the screen, else the agent's cursor or the pointer. While the bubble is open the plate is hidden (`Pet::covered`). With the octopus chosen and no plate on the screen the ear's octopus says it (`octo::Teller`): it comes first, and the bubble without a face opens at it once it has settled. The engine's and the ear's are one to the person: whichever is out writes where it sits (`octopus-seat` in the support folder, `octo::mac::seat`), and the other goes on from there. Return and Esc for a note are taken in `overlay/keys.rs`; for the offer to go on they are given up at the first other key.
- The stop button works through the ear. The ear follows the engine through `watch` (`daemon::follow`), and a click sends `stop` with `why: button` to it and to the engine of every window worked in from the background (`daemon::press_stop`). The other way round, the ear tells the engine that the person speaks and that their words wait (`daemon::tell_speech`, `engine/speech.rs`): the steps of the task under way stop for them, and the cursor at work listens by itself, so there are never two. To someone who connects in the middle of a task, `watch` first reports the open tasks. If there is no ear, the engine shows the same icon while it works, whatever the `overlay` setting. On Windows the button is «Стоп (Esc)» in the panel of the icon by the clock.
- The log of steps goes to `~/Library/Application Support/figaro/engine/journal.jsonl`.
- The settings are `engine/prefs.rs`, the file `engine-settings.json` beside the socket.

The executor (`exec.rs`, `motion.rs`, `dsl.rs`, `keys.rs`) comes from the first version.

### Workspace and learned procedures

The window opens on Workspace (`win/tasks.rs`, `win/session.rs`). It shows the engine's
reported phase, a bounded set of phase labels, the last observed app/window with the time
since reception, a command field and task history. Phase labels are not a completion
percentage. A stop remains available while the engine holds a task, including questions
and planning. Refresh requests an observation; it does not run a task.

History filters separate reported completion from failures and uncertain checks. Both
live runs and persisted pilot history decode result checks and stage timings through
`activity::Step::finish`. A successful step without recorded checks is explicitly labeled;
a screen-change check is not presented as verification of the whole task. Old logs remain
readable without invented evidence. No new engine status or dispatch guarantee is implied.

Learned tasks (`win/library.rs`) is a read-only, searchable view of compatible recipes
from `recipes::remembered`. It shows parameterized steps and reuse counts from the existing
store. Viewing a recipe never executes it, modifies learning policy or grants consent for
replay. Connections retains the former Start page's voice/chat setup. The existing desktop
face, cursor, questions, takeover and confirmation mechanisms are retained.

## 3. Permissions

What you need to know for clicks to really go through:

1. **macOS checks the "responsible" process.** If a terminal or an IDE started the program, their permission is checked, not ours. So the program restarts itself as an independent process (`identity.rs`), and the background engine and ear are started by macOS itself (`open`, `opened_by_system`): a process we start ourselves is still counted with that program when macOS asks about recording the screen, and the window would name it instead of Figaro. Started from Figaro's own app, they are started directly, through `setsid`. To check: `--check-permissions` must show `self_responsible: true`.
2. **A permission is tied to the signature.** `bundle.sh` signs the program with a permanent local certificate, whose signing requirement does not change between builds. Your own certificate is given in the `FIGARO_SIGN_IDENTITY` variable.
3. **An old entry in the permission list.** If the signature has changed, the switch stays on, but only the wallpaper comes instead of the screen. Dragging the program in again does not replace the entry. The button “Allow” (`allow.rs`) therefore removes our entry while there is no access and asks again; by hand it is `--re-register ScreenCapture`, which runs `tccutil reset` for our entry only.
4. **Screen Recording** takes effect only after the program is restarted.

## 4. Modules

| Module | Role |
|---|---|
| `engine/` | the engine: `daemon.rs` (the process and the CLI), `runner.rs` (queue, freshness, barrier, checks), `frames.rs`, `fresh.rs`, `probes.rs`, `macos.rs` (AX, OCR), `background.rs` (macOS: one chosen window, also while others cover it: its picture, text and controls by window number, and input that leaves the person's pointer, front window and clipboard alone; it refuses a window that is minimised, on another desktop or cannot be told from its neighbour), `windows.rs` (UI Automation: the window's controls and what is under a point; OCR), `protocol.rs`, `prefs.rs`, `world.rs` + `selftest.rs` (a synthetic desktop) |
| `activity.rs` | the state for the window and the cursor |
| `win/` | the window, on egui: a list of sections and pages of cards. `kit.rs` has the rows, `providers.rs` the planner choices and Connections page with the chats, `answers.rs` whose voice speaks the answers, `guide.rs` the first set-up step by step, with its show of dots in `guide/dots.rs` and its plain drawings in `guide/plain.rs`, `beside.rs` the small window next to System Settings, `about.rs` the version, the log and the licences from `THIRD_PARTY.txt`. `shot.rs` draws any of it in memory, for `--window-snapshot` and for the made-up programs of `compare.rs` |
| `overlay/octo/` | the octopus, a look of the agent's cursor the person may choose |
| `overlay/` | the agent's cursor: `draw.rs` draws, `mac.rs` and `win.rs` are the window on top of everything, left out of the engine's frames |
| `exec.rs`, `motion.rs`, `dsl.rs`, `keys.rs` | the executor, the cursor's curve, the command language, the keys |
| `desktop.rs`, `desktop_win.rs`, `unfilmed_win.rs` | CGEvent (macOS) or SendInput (Windows) with our own events marked, screen capture, permissions, watching the person's input |
| `ipc.rs` | the sockets of the engine and the ear (Unix on macOS, AF_UNIX on Windows), starting in the background |
| `identity.rs` | an independent process for the permissions |
| `ear.rs` | the ear: the dictation process (`crates/dictation` on macOS, a held key + `voice.rs` on Windows), `engine listen`, `ear start\|status\|say\|shutdown` |
| `pilot.rs` | the pilot: voice → plan → engine, confirming risky steps, tokens |
| `review.rs` | the second look at a risky step with full access: its rules, what it is shown, reading its answer |
| `brain.rs` | who thinks (Claude Code, Codex or Ollama) and which Claude or Ollama model, the recommended Ollama models and the check that Ollama answers; the address and token of the person's own server, in `brain.json` |
| `usage.rs` | how much of the Claude or Codex plan's limit is used and what share a task takes (`usage.jsonl`) |
| `instant.rs` | short commands done without the planner: scrolling, tabs, back and forward, zoom, copy and paste, a named key, «again» |
| `sketch.rs` | the marks of a drawing: targets by name, by number or by pixels; «erase it» |
| `notes.rs` | the person's notes for the agent (`notes/*.md`): which go into a round, and writing down a rule said aloud |
| `tabs.rs` | which browser tab is Figaro's and which page is open already; its own pages are kept in `tabs.json` (owner only, a week) |
| `memory.rs` | the last tasks and those cut short, with their plan and steps, in `memory.json` (owner only, a week); the running task is written every round. Only the pilot writes it; the window deletes it |
| `compare.rs` | `pilot compare`: the same tasks for different planners in made-up programs drawn in memory; stands in for the pilot's screenshot and engine |
| `ownapp.rs` | a bare program outside any app (`cargo install` leaves one in `~/.cargo/bin`, Mac): makes `~/Applications/Figaro.app` of itself, signed with a certificate of this Mac made once, and runs every command there; a newer program replaces the one inside under the same signature, so permissions stay. A `Figaro.app` it did not make is used and never changed. build.rs also puts `Info.plist` into the program itself |
| `install.rs` | opened from Downloads, the Desktop or a disk image (Mac): offers to move itself to Applications, puts the downloaded copy in the Trash and starts from there |
| `watchdog.rs` | in the engine, the ear and the pilot: a process at a full core or more for 3 minutes while it has no task ends itself (exit code 70); `home::watch` starts the ear and the pilot again, the engine starts with the next request |
| `report.rs` | diagnostics for us: a line for every task in `tasks.jsonl` (time of each round, tokens, how the steps ended, no task text or screen), and the report the person sends by hand, cleaned of keys, mail and their name |
| `debug.rs` | the debug mode: a page about each task in `debug/` of the support folder (what the model was shown and answered, what came of it, time and tokens) |
| `files.rs` | files by commands: a folder's list, moving, renaming, the Trash; what is allowed, the list for the person, writing the changes down and putting them back |
| `ground.rs` | a click's target by name or number: the window's control in the list, otherwise a point from the person's own server, if there is one (`/v1/ground`); the `ground` event |
| `datadir.rs` | the folder with settings, models, logs and sockets |
| `chat.rs`, `agent_guide.md` | for the Connections page: the `figaro` skill for Claude Code and Codex; `engine guide` prints the instructions for an agent |
| `onpath.rs` | the command `figaro` without a password: on macOS a link `~/.local/bin/figaro` to the running bundle (a link of ours that leads elsewhere is replaced, anybody else's file is left), on Windows the program's folder on the user's `Path` (HKCU) with `WM_SETTINGCHANGE`. Chats are then told `figaro`, or `~/.local/bin/figaro` when the shell's PATH lacks that folder, never a path with a home folder |
| `home.rs` | the window's first page, Voice: what is not granted, starting the ear and the pilot |
| `allow.rs` | the button “Allow” for Accessibility and Screen Recording, and the small window beside System Settings that says what to turn on |
| `setup.rs` | what the first set-up left behind: the step, the mark that it is over and whether the voice is wanted; the panel's request to open the settings |
| `logo.rs` | the program's icon, drawn at any size |
| `overlay/dots.rs` | which dots of the menu bar icon are lit in each state, and how wide the icon is; on Windows only the states |
| `overlay/tray.rs` | Windows: the icon by the clock and its panel, `--tray-snapshot` |
| `overlay/menubar.rs` | the icon in the menu bar, which is also the stop button |
| `update.rs` | a newer version from the site (`/update/latest.json`): fetched and checked in the ear's process (it has the icon), put in place by a small script that outlives all our processes and brings the old program back if the new one cannot be put there; on Windows the checked installer, run without a window by a PowerShell script that outlives our processes |
| `overlay/face.rs` | how the logo's face blinks and winks in the first set-up |
| `overlay/hand.rs` | the plate at hand on every system: its forms, the words heard so far (`hearing`), its place (`pet.json`), how spoken words join a command being typed, what it looks like by what is heard and what the agent does (`Work`, which the ear works out from the engine's events), and whose the pointer on it is while the agent works (`Rests`): the agent's own clicks go through the plate |
| `overlay/tells.rs` | what the person is told now and in which words, one order for both ways and both systems: `says` for the line on the screen, `at_pointer` for the pointer. Before the agent's first deed and after its last the ear speaks, and the engine's cursor shows only the deeds (`Yields`). `tidy` takes the marks of a text format out of an answer, `plain` tells trouble on one row with files by name alone |
| `overlay/words.rs` | Windows: the pill with words at the pointer, drawn with the system's font |
| `overlay/pet_win.rs`, `pet_view.rs` | Windows: the plate at hand, a see-through window of the ear's process that takes the keyboard only for its line, and the questions with their buttons; `pet_view` draws it and asks the system nothing |
| `overlay/pet.rs` | macOS: the plate at hand over every program, in the ear's process: a panel that takes the keyboard without making our process active, its line to type in, the microphone; the switch `face` in `engine-settings.json` (unset: only without the voice) |
| `overlay/panel.rs` | what drops from it at a click: the plate, the tiles and the bar of the plan's limit |
| `../crates/lang` | the language of the interface: the code holds only the English text, in `tr!("English")` and `trf!`. Russian, Spanish, French and Romanian are tables keyed by the English text, `tr/ru.json`, `tr/es.json`, `tr/fr.json`, `tr/ro.json`, built into the program and read into a map once; a missing line is shown in English. `trf!` formats the English pattern with each argument between two marks and puts the marked values into the translated pattern in the same order, so a translation keeps the `{}` of its English (a test checks it); a name such as `{why}` is translated only when it is passed as `why = why`. `scripts/tr-strings.py` collects the English texts, adds new ones to the tables and with `--check` lists what is missing. The choice is the file `language` beside the settings, and every process rereads it once a second |
| `../crates/dictation`, `../crates/macperm` | dictation (the key, recording, and the recognition: `figaro-hear`, Apple Speech and Whisper) and macOS permissions; `crates/dictation/README.md` says how it works. On Windows only the models of `dictation` (`models.rs`: addresses, download, checksum) and `quick.rs`, which speaks to `figaro-hear`, are built |
| `../hearing` | `figaro-hear`: speech to text by TinyASR, a separate program under the GPL. Figaro starts it at the first phrase and hands it sound through its input; nothing of it is compiled into `figaro`. The protocol is at the top of `hearing/src/main.rs` |
| `forbidden.rs` | apps the engine and the pilot do not work in |
| `main.rs` | the start and the service flags |

**Left from the first version** and still used:

- `cli.rs`: where Codex, Claude Code and Ollama are on this computer, how they are signed in, and running one with a time limit;
- `voice.rs`: dictation through `figaro-hear`, Whisper or a transcription service, recording on Windows; the voice of the replies, the system's or a model on the person's own server (`/v1/audio/speech`), sentence by sentence;
- `settings.rs`: `settings.json`, how dictation is recognized and, on Windows, the key held to speak;
- `permhelper.rs`, `dragout.rs` (macOS): where the System Settings window is and dragging the program into its list, for `win/beside.rs`.

## 5. What has been checked

| What | State |
|---|---|
| The ear: the queue of phrases, their lifetime, waiting in `listen` | unit tests in `ear.rs` |
| Dictation: pauses against the room's level, which early text may answer | unit tests in `crates/dictation` (`audio/pause.rs`, `session/early.rs`); the time saved on a recording: `cargo run --release -p figaro-dictation --example early -- recording.wav` |
| Dictation on a real Mac: the key, recognition, `engine listen` | not checked |
| The pilot: reading the plan, risky steps, "yes", Return in a messenger | unit tests in `pilot.rs` |
| Short commands without the planner: which phrases are one, «again» | unit tests in `instant.rs` |
| The pilot: a command, a question, noise or unclear | 17 made-up phrases on a real model, with no actions: `cargo test --release phrases_are_told_apart_live -- --ignored --nocapture` (about $0.17) |
| The pilot with a real planner and screen | not checked |
| The engine's self-checks (`--engine-selftest`) | 48/48 |
| A click through AX (`AXPress`) on the Apple menu in the real system | checked |
| `set … to`: text fields and pop-up lists in one step | on real AppKit and SwiftUI fields and lists of a hidden test window, from inside its own process; the click and typing in its place (web pages) only on the engine's test desktop; not checked in other programs, nor on Windows (compiles) |
| `set`: sliders, steppers, switches, sections and rows without the pointer | on real AppKit and SwiftUI controls of a test window, from inside its own process; not checked in other programs, nor on Windows (compiles) |
| Windows: a build without warnings, `cargo test`, `--engine-selftest` | pass (21/21) |
| Windows: `engine observe` on a real screen: the frame, the app in focus, the window's controls | checked without input (`dry_run`) |
| Windows: OCR on a saved frame (`cargo test -- --ignored ocr`) | checked |
| Windows: the pilot with the real Claude Code, the engine in `dry_run` | checked: 3 rounds, plan → steps → new frame |
| Windows: real clicks and typing: the pilot opened Notepad and typed "привет" (hello) | checked |
| Windows: voice → local Whisper → pilot → clicks (`pilot --wav`: "Open the calculator and work out 12×7" in Russian → 84) | checked; Whisper small on the CPU takes about 2.5 min a phrase |
| Windows: a long task over two programs (Calculator → Notepad) with Claude | checked: 113 s, 12 rounds |
| Windows: OCR check of small text on a 4K screen | fails: the frame is shrunk to the limit of Windows OCR |
| Windows: the ear with a microphone (right Alt), the agent's cursor on the screen | not checked |
| Windows: clicks through UI Automation patterns, the bounded tree walk, Chromium trees, layout-mapped punctuation, double-click time stamps | compiles; not run on a real Windows machine |
| Unit tests (`cargo test`; they do not look at the real screen unless `FIGARO_TEST_SCREEN` is set) | pass |
| The CLI on a real screen: autostart, `observe`, `run`, `stop`, busy, a killed client, `shutdown` | checked on steps without input (`sleep`, `release`) |
| `engine watch` and the window | checked without input (`dry_run`) |
| The agent's cursor: a window on the screen, absent from the engine's frames, the phases in a live run | checked without input (`dry_run`), the change of phases by the `engine-serve.log` log |
| The "With a cursor" mode: the flight, the frame, the ring, the caption | checked live on Calculator (clicks through Accessibility and typing), by the frames of a temporary build whose overlay may be captured |
| Stopping: Esc, the Stop button, the person's input, no going on, released keys | checked by tests on the synthetic desktop (`guard.rs`, `daemon.rs`, self-checks 35–36). The menu bar button is seen on the engine's frame. A real Esc and a click on the button: not checked |
| Our own events do not count as the person's input (`--input-selftest`) | checked |
| Real clicks and typing through the engine | not checked |
| Checks without a model in real apps | not checked |
| Forbidden apps (passwords, terminals, sign-in windows, password fields) | on the test desktop (self-checks 18–20); not checked in real apps |

### Engine identity and predicate stages

Observed application identifiers and named containers travel from platform probes through
grounding to the final hit check. Optional exact matching strengthens the existing
role/title query without changing legacy substring semantics. Strong selectors do not
fall back to unchecked input when the provider cannot revalidate them.

The runner shares read-only AX/OCR predicate polling between optional pre-action
`wait_for` conditions and post-action `expect`. Enabled-state predicates require a known
provider value. Partial observations remain uncertain rather than proving absence.
Final predicate evidence is included in step results, including failed and unavailable
checks. Readiness does not waive frame freshness, stopping, protection or effect checks.
The chat/pilot delegation architecture is unchanged.
