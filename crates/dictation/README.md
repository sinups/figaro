# dictation

Dictation as a separate module: a key in any app, recording, recognition on this Mac. There is no window here. In Figaro the module runs in the "ear" process (`app/src/ear.rs`): what was said goes to the agent, not to an input field.

## In Figaro

- **`Settings::hand_over`.** The text is not pasted or typed anywhere. The program takes it from `Status::handed` together with the dictation number. Typing while speaking is turned off in this mode.
- **`settings::set_data_dir`.** The program's own folder for settings and models. Figaro sets `~/Library/Application Support/figaro/dictation`.
- **Models are searched for only in the module's own folder.** Folders of other programs are not read.
- **On Windows only `models.rs`, `quick.rs` and `text.rs` are built.** The window downloads the same models with them; the key, the recording and the recognition there are the program's own (`app/src/ear.rs`, `app/src/voice.rs`).
- **Hearing early** (`session/early.rs`, `audio/pause.rs`). At a pause of 400 ms with the key still held, what was said by then is recognized in the background; if only the room is heard after it, that text answers when the key is let go. `cargo run --release -p figaro-dictation --example early -- recording.wav` shows how much sooner on a recording.
- **Words while speaking** (`show_while_speaking`, `Status::so_far`). With an engine on this computer the recording is recognized anew about every 300 ms, more seldom when the engine is slower (`quick::shown_interval_ms`), up to 30 seconds of speech. It is only for showing: a recognition that decides the text cancels it.

## How it works

| Part | What it does |
|---|---|
| `mac/hotkey.rs`, `gesture.rs`, `shortcut.rs` | a key in any app: hold, press, double press, cancel |
| `session/` | the course of a dictation: microphone, recording, recognition, handing over the text |
| `quick.rs` | speech to text by `figaro-hear`, a separate program beside this one (TinyASR; `FIGARO_HEARING` names another folder with it): starting it, asking it, its models |
| `engine.rs`, `mac/speech.rs` | the choice of the engine; speech to text: Apple Speech (no download) or whisper.cpp on Metal |
| `models.rs` | the models: download with a SHA-256 check |
| `audio/`, `text.rs`, `vocabulary.rs` | audio preparation, text cleanup, vocabulary |
| `indicator/`, `flight.rs`, `tones.rs` | drawing the indicator, the "word flight", start and end sounds |

Defaults: the ⌥ key — hold or double press, Esc — cancel; recognition is "Automatic": the most accurate Whisper model (large-v3 turbo) if it is downloaded, otherwise `figaro-hear` if it is there and has a model of the person's language, otherwise Apple, and any downloaded Whisper model if Apple cannot.
