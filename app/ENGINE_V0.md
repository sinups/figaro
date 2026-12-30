# Engine v0: specification

A computer-use engine with three levels:

| Level | Who | What it does | What it does not do |
|---|---|---|---|
| **P** — planner | Claude Code (cloud) | Writes a scenario of steps with `expect` / `on_deviation` / `escalate_if`, handles escalations | Does not look at every frame, does not wait for animations |
| **V** — vision | Holo-3.1-9B, local | Finds a target → coordinates; answers "yes/no" to a visual check | Does not plan, does not execute |
| **R** — reflexes | Rust | Frames, AX, OCR, frame diff, executor, freshness checks, barriers, measurements | Does not "understand" the task |

Numbers without a source are v0 starting values. They need tuning on real runs.

**Windows**. The protocol and the checks are the same. Only the bottom layer differs: capture through GDI, input through `SendInput` (our own events are marked in `dwExtraInfo`), human input through low-level hooks, AX through UI Automation with the same role names as on macOS. An app's "bundle" is its exe name (`notepad.exe`). The socket is AF_UNIX in the user's folder. OCR is Windows.Media.Ocr.

---

## 1. Central principle: a command carries the frame it was decided on

1.1 Every command carries a `frame_id`: the frame it was decided on. Only R issues a `frame_id`. The planner and V do not make it up; they receive it with the observation.

1.2 All events share one monotonic clock: frame capture time, command start and end, user input. The source is `mach_continuous_time` in R, the unit is microseconds since the start of the session.

1.3 R checks freshness before execution. A command is rejected with the status `skipped/stale_context` if at least one of these happened after its `frame_id`:

| Reason (`reason`) | Condition |
|---|---|
| `user_input` | the event tap caught human input later than `frame_id` + quiet period |
| `display_changed` | the display layout or the active display changed |
| `focus_changed` | the active app or window changed, and not because of our command |
| `screen_changed` | the screen changed **significantly** and **not because of us** (1.4) |

1.3a `screen_changed` is not checked for keys, text and a click on a named element. Accessibility decides:
- `text` and `key`: the app in front (bundle id) is the same as at the `observe` of the decision frame, and the focus is on the same element. Or our own command moved the focus after that frame (⌘N, then text). A dialog that appeared by itself does not pass the check.
- `click X,Y` with `"element"`: that element is still under the point. A label or an icon inside a button counts as the button itself (up to three parents).
- `click X,Y` without `"element"` on drawn content (a slide, a canvas): the window is the same, the spot had not changed before our first step, and there is no button under the point. So only our steps changed the screen, and the model planned them as a sequence.

If this cannot be confirmed (the decision frame is not from `observe`, Accessibility is silent, the app is different), the usual rule 1.4 applies. Human input (`user_input`) is always checked, and checked first. Why: a window that opens with an animation, a page that is still loading or a button highlight after our click used to break every step, and the pilot lost whole rounds. Self-tests 29–31.

1.3b The “With cursor” mode (`mode: cursor`). Before an action the engine sends a `show` event:

`{"type":"show","step":1,"act":"aim","at":[448,726],"frame":{…},"text":"7"}`

- `act`: `aim` (before a click), `press` (the click goes in at this moment), `type`, `typed` (the text is in; the look at what has changed is still ahead), `key`, `scroll` (`text` is `up` or `down`). `at` and `frame` are in desktop points. Without `at`, the pointer itself moves.
- Before each click there is a flight to the place (`overlay/flight.rs`). With the usual cursor on macOS the system pointer itself glides there, 0.16–0.36 s depending on the distance, the drop stays at it and `at` is not told. The octopus flies there itself, 0.10–0.22 s and 40 ms more, and the system pointer is placed at the point as soon as it arrives. Freshness is checked after this wait, so anything that happened during the flight cancels the step as usual. A step that names its control in `element` is checked during the flight instead, and never presses before the cursor has landed; if more than 60 ms of the flight were left, the person's input, the control and the app under the point are checked once more after it. On Windows this is so only with the octopus (`cursor: octopus` in the settings): the drop there follows the pointer, and no `show` is sent. For `set` on a named field the last frame will do, if it is no older than 0.3 s: the field is checked by what Accessibility says of it.
- Text is shown only after the checks for forbidden apps and password fields.
- A click that is not a plain one has `"how":"right"`, `"middle"` or `"double"`. `down` sends `"act":"drag"`, `up` sends `"act":"drop"` after it: between them the cursor goes with the pointer, whatever steps there are. A `move` with nothing held sends `"act":"move"` as the pointer starts; nobody waits for the cursor there.
- Work outside of the engine (files put in order, a program opened) the pilot tells over its `task` connection: `{"hands":"does","act":"files|look|open","text":"Moving files: 4"}`, and `{"hands":"does"}` when it is over. The watchers get `{"type":"does",…}`. It is only to be shown: nobody waits for it, and a later `show` comes before it.
- `show` is visible to watchers (`engine watch`) and to `engine run --all`. It is not written to the journal. Self-tests 32–34.

1.4 What "significantly and not because of us" means:
- **Comparison.** The decision frame and the current frame are scaled down to 1/4 and split into 32×32 tiles. A tile counts as changed if the mean brightness difference is more than 6/255.
- **Our own changes (mask).** Tiles "expected from us" are subtracted from the changed tiles. Expected tiles are:
  - the area around the points of our confirmed commands after `frame_id` — a 96 pt radius;
  - the input field we typed into;
  - the region that R declared in a barrier (§4).
- **Significant change.** The remaining changed tiles touch the **target area** of the command: the target rectangle plus 48 pt, or, for a click without a rectangle, a 64 pt radius around the point. Separately, a change in more than 20% of the screen tiles is significant: a window moved or a new one opened.
- **Noise.** The cursor, a blinking caret, the menu bar clock and spinners are filtered out:
  - the caret and the clock are suppressed by a persistent mask of noisy zones, which is updated while the screen is calm;
  - the cursor is filtered out by its position.

1.5 If a command is rejected as stale, it is not executed and not retried automatically. R immediately captures a new frame and returns it with the rejection.

---

## 2. Commands and their life cycle

### 2.1 Language

A line-based command language: one command per line. Commands: `move`, `click`, `drag`, `scroll`, keys, `text`, `hold`, `release`, `sleep`, `wait`, `stop`, `confirm`.

Each scenario step is a JSON object with a command and our fields:

```json
{
  "step": 7,
  "frame_id": 1042,
  "do": "click 512,388",
  "target": {"text": "Send", "role": "AXButton", "bbox": [470,370,560,405]},
  "expect": [{"ax_absent": {"role": "AXSheet"}}, {"ocr_present": "Sent", "region": "window"}],
  "timeout_ms": 4000,
  "on_deviation": ["retry_fresh", "escalate"],
  "escalate_if": {"attempts_gt": 1},
  "risk": "send"
}
```

- `target` is needed for the freshness area (1.4) and for finding the target again.
- `timeout_ms` is at most 30000: a larger one is taken as 30000.
- `until`, with `sleep N`: the sleep ends as soon as these words are in the window's title, on one of its controls or drawn on the screen (looked for every 0.5 s); after N ms without them the step fails.
- `until`, with `scroll N`: the view goes in parts, with a look after each, and stops where these words come into view. The step fails when N or the end of the page is reached without them. If the pointer is outside the window in front, it is brought over it first: the wheel turns what is under the pointer.
- `still_ms`, with `sleep N`, is for a page on its way: the sleep ends once the screen has changed and then been still that long, or has not changed for twice as long; one with `until` fails once the screen has been still that long without the words, and ends without a failure if the text on the screen could not be read. One or two tiles, a blinking caret, do not count as a change.
- Cmd/Ctrl+S, Cmd/Ctrl+O (and with Shift) are meant to ask for a name: a dialog that opens after them with a text field in focus is no `dialog_appeared`, and the next steps go on in it. In a file dialog of Windows a name is typed, not set through UI Automation: the dialog shows a name set that way and saves under the one it had before.
- If `do` has no coordinates but there is a `target`, R asks V to find the target on the current frame. The step's `frame_id` is then the frame V searched.

Click at a point and the press channel:

- `click X,Y [left|right|middle] [N]`, `doubleclick X,Y` and `tripleclick X,Y` — a click at a point of the decision frame in one step. Coordinates are absolute only, in frame pixels. A double or triple click is one gesture the app sees as such (it selects a word or a paragraph), never single clicks in a row, and never goes through `AXPress`.
- A click or `down` while the button is still held from an unfinished drag lets it go where the pointer is first, then presses as asked; it used to fail with “Mouse button is already held”.
- `text` types everything after the one space that follows the word, so `text  (x)` types ` (x)` with its leading space.
- Before a click the engine asks Accessibility which element is under the point. If it is a standard macOS control (`AXButton`, `AXCheckBox`, `AXRadioButton`, `AXPopUpButton`, `AXMenuButton`, `AXMenuItem`, `AXMenuBarItem`, `AXDisclosureTriangle`) with the `AXPress` action and it is not inside an `AXWebArea`, the engine calls `AXPress`. The cursor does not move.
- On Windows the same is done through UI Automation: the engine takes the smallest element under the point, or the control it is a part of (a button's label), and if it is a button, check box, radio button, menu item, link, tab, list item or tree item outside a web page, it calls the pattern that does a click's work: Invoke, else Toggle, else SelectionItem, else ExpandCollapse. A list or tree item with both Invoke and SelectionItem (a file in a folder) gets a real click of the mouse: Invoke would open it there, as a double click does, while in other lists it is what one click does. The call runs on its own thread and is waited for up to 1.5 s; it is delivered when it returns or when the app shows a new window (a dialog it opened may hold the call until it closes). An error that says the control was not pressed brings the mouse; no answer, a busy app or a general failure do not, as with `AXPress` below. UI Automation does not bring the control's window to the front for it.
- `set X,Y VALUE` brings the control under the point to a state through Accessibility (UI Automation on Windows); the cursor does not move and no keys are sent. The control is the nearest one the point is a part of: a label in a cell in a row means the row.
  - a number: a slider or a stepper, in its own units (`elements` shows `40 of 0–100`). One that cannot be set at once goes step by step. The nearest value it takes is a success, `checks` says which: `control_state: it is 50 of 0–100, the nearest it takes to 40`;
  - `on`, `off`: a check box or a switch; `open`, `closed`: a tree's folder or a section; `selected`: a row, in place of those selected before, and the list gets the keys.
  - What the control says afterwards decides the result. It is already so → `succeeded`. No such control there, a value out of range or a control that stayed as it was → `failed/execution_failed` with what to do instead. The pointer is never used in its place, except for a text field, see below.
  - `set X,Y to TEXT` on a text field: the text takes the place of what was there; nothing after `to` empties it. It goes in over a selection, as if typed: text written straight into `AXValue` shows, but a search field, a combo box and SwiftUI do not tell their program of it. Where that cannot work (a web page, a program's own controls), the engine itself clicks the field, selects the old text and types, in the same step; `via` is then `pointer`. A field that does not tell its text is typed into with nothing selected.
  - Refused: a password field; a text area, or a field of several lines, that has text (it would be lost); a line break in a one-line field. Return is never pressed. On Windows an empty field of a page that says it takes several lines gets them all in one step, with Shift and Return between them.
  - `set X,Y to ITEM` on a pop-up list opens it, presses the item with that name (letter case aside) and checks what the list shows. No such item, or a disabled one → the list is closed again and the message tells what it has. A list on a web page is not opened this way: click it.
- `menu NAME > NAME` presses an item of the menu bar of the app in front by its names, as the bar shows them (`menu File > Save As…`; letter case, spaces and a final «…» aside). No pointer, no picture, no keys: on macOS through Accessibility, on Windows through UI Automation, which opens each menu on the way and closes it again on a failure. On macOS a shorter path is matched by its end, so `menu New Slide` is enough when only one menu has it; the Apple menu is left out. A greyed-out item, a name that is not there (the message lists what is), or an item that is a menu itself fails the step. `via` is `ax`.
  - `element`, the freshness check and the forbidden apps work as for a click.
- Everything else is clicked with the mouse: input fields, pages in a browser, Electron, right and double clicks, clicks with keys held. The mouse is also used when the control definitely refused `AXPress` (no such action, the element is gone). If the app did not answer in time, the click is not repeated: the press may have worked, and the effect check decides that.
- `"element": {"role": "AXButton", "title": "Send"}` in a step is the element the agent meant. If a different one is under the point, the step is skipped: `skipped/stale_context`, `reason: stale_target`, and nothing is pressed. The hit test sometimes stops at the page or pane around a control, or at a picture inside it: then the engine looks for the element from there, up and down, and goes on if it is under the point. What merely covers a control does not contain it, so that is still refused.
- A standard control under the point calls itself disabled (`AXEnabled = false`) → it gets a real click, never an Accessibility press: some apps (Telegram's stickers, Qt and Electron ones) report working controls as disabled. If nothing changes, the effect check ends it as `failed/no_effect` (§7.5).
- `"pointer": true` — click with the mouse even if the control can be pressed through AX.
- `metrics.via` of a click: `ax` or `pointer`.
- AX requests wait for the app's answer no longer than 0.25 s (UI Automation on Windows: 2 s a call, and the list of controls stops after 0.7 s with what it has). The engine's own windows (the agent cursor) do not count as a target.
- While a menu bar menu is open, macOS reports `UserNotificationCenter` as the front app. So a click on a menu bar item, a menu button or a pop-up button does not produce `app_changed`. Returning to the previous app after the menu closes does not either: `checks` gets `window: confirmed`.

### 2.2 The `begin` / `delta` / `ready` / `cancelled` stream

These are step events between the source (P or V) and the executor:

| op | Meaning | What R does |
|---|---|---|
| `begin` | the step is announced (`step`, command type) | reserves the number. For `text`, opens the typing field |
| `delta` | part of the data (text, preview) | `text`: appends to the typing stream. Other commands: nothing |
| `ready` | the step is complete | queues it for execution |
| `cancelled` | the step is cancelled | removes the step if it has not started. Interrupts text typing in progress. Lets a running `move`/`drag` finish. Does not touch neighboring steps |

- Execution starts only on `ready`. The exception is `text`: typing may start on `begin`.
- The `step` number runs through the whole scenario and grows strictly by 1. A skipped or repeated number is a protocol error. R does not repair it on the fly but stops the scenario (§5.3).
- In v0 the scenario arrives from P as a whole: all steps get `begin` + `ready` at once. Streaming is needed only for V's answer with coordinates and for long `text`.

### 2.3 Strictly one at a time

The execution queue is sequential, the limit is 256 steps. On overflow the answer is `failed/queue_full` and the scenario stops.

### 2.4 "In flight until confirmed"

A step has these states: `queued` → `running` → `in_flight` → `confirmed` | `failed` | `skipped` | `interrupted`.
- `in_flight`: R has already sent the input to the system, but `expect` is not checked yet.
- `confirmed`: a successful result with an end timestamp **and** a satisfied `expect`. If the step has no `expect`, just a successful result. This is our stricter version.

Every observation for P and V includes two lists:
- `confirmed` — the command line and the time;
- `in_flight` — steps without confirmation.

The rule in the P and V prompts: do not repeat a step while it is in flight.

### 2.5 Statuses and codes

The statuses: `succeeded`, `failed`, `skipped`, `interrupted`.

| Status | Codes |
|---|---|
| `failed` | `invalid_command`, `execution_failed`, `expect_failed`, `no_effect` (§7.5), `repeated_no_effect` (§7.5), `forbidden_app` (§6.6), `target_not_found`, `timeout`, `queue_full` |
| `skipped` | `stale_context` (+ `reason` from 1.3, and also `app_changed` and `dialog_appeared` from §7.5, `stale_target` from §2.1), `after_failure` (the rest of the batch, §5.1), `budget_exceeded` |
| `skipped` | `person_spoke`: the person has said something new to the task (6.5) |
| `interrupted` | `user_input`, `review_cancelled` (refusal in `confirm`), `stop` |

Result: `{step, status, code, reason?, started_us, ended_us?, held, metrics, checks?}`. `checks` holds the outcomes of the checks without a model (§7.5). Only `succeeded` has the end timestamp `ended_us`.

---

## 3. Holds

R attaches `held` to every result: the modifiers and mouse buttons that are held down. Repeating a `hold` of the same thing does nothing. A hold survives across steps and is lifted by the `release` command, by a failure (§5.1) or by human intervention (§6). An `up` sent after a failure has already let the button go succeeds with a note saying so, instead of failing on a button that is no longer down; an `up` with no button pressed before it still fails.

---

## 4. Automatic barrier after actions that change the interface

The next input must not be sent until the new state is visible on a frame. R sees to this by itself.

4.1 **Which actions set a barrier:**
- click and double click;
- `Return`, `Esc`, `Tab`, shortcuts with ⌘;
- `text` if it contains a line break;
- `drag`;
- launching or switching an app;
- `scroll` of more than 3 lines.

A step can be marked `"barrier": false` so that no barrier is set.

4.2 **What the barrier does:**
1. Waits for the screen to settle: 2 frames in a row with less than 0.5% of tiles changed. Minimum 80 ms, maximum `timeout_ms`.
2. Captures a new frame and gives it a new `frame_id`.
3. Checks the step's `expect` (§7). Until it is satisfied, the step stays `in_flight`.
4. Declares the changed region "our own" for rule 1.4.

4.3 **The next steps after a barrier.** A step decided on a frame **before** the barrier is executed only if:
- its target is not in the changed region;
- or the step has `"after_barrier": "rebase"`. Then R finds `target` again on the new frame (through AX or V) and substitutes the new coordinates.

Otherwise the step gets `skipped/stale_context` with `reason=screen_changed`.

---

## 5. Failures

5.1 A step failure (`failed`, `interrupted`) leads to three actions:
- **lift all holds**;
- **skip the rest of the batch** with the status `skipped/after_failure`;
- return a report that lists explicitly what is already confirmed and what was in flight.

The report also gets a rule for P: "earlier steps may have already worked — do not repeat them blindly".

5.2 The failure is then handled like this:
1. R runs the step's `on_deviation` in order.
2. If `on_deviation` is exhausted or `escalate_if` fired, the scenario stops and an escalation package is built (§8).

5.3 R does not repair desynchronization on the fly but starts from a clean state: stop, lift the holds, new frame, escalation. Desynchronization means a step number error, a queue overflow or an internal executor error.

5.4 Calls to P and V are retried on temporary unavailability (`busy`, 5xx) with delays of 1, 2, 4, 8, 10 s. A rate limit (429) means an immediate stop and a message to the human. Esc cancels the wait.

---

## 6. A human nearby

6.1 The event tap catches human input:
- mouse movement → `pointer`;
- keys → `keyboard`;
- buttons, dragging, scrolling → `click`.

R marks its own events in the source field. The movement threshold is any non-zero offset.

6.2 Quiet period:
- `pointer` — 1000 ms;
- `keyboard` — 1500 ms;
- `click` — 1500 ms.

6.3 What happens on an intervention:
- **The running step.** If input has already started, the step gets `interrupted/user_input`, otherwise `skipped/stale_context`.
- **Holds.** Conflicting holds are lifted.
- **Event for P.** R sends `user_interrupt {scope, since_us, latest_us}`.

6.4 Work resumes automatically: after a silence as long as the quiet period, R captures a fresh frame, and the next step is decided on it. If the human intervened three times in one scenario, the scenario is paused with the question "continue?".

6.5 Stop by the human (`engine/guard.rs`). Ways to stop: one Esc, a click on the icon in the menu bar, `engine stop`, and for a pilot task also a click, scrolling and keys. In the first second of a pilot task its clicks and keys are taken for the ones that sent it and do not stop it; Esc does. Shift, Ctrl and Alt alone, the volume and media keys and the lock keys stop nothing on either system; on Windows, where a held modifier would join our click, a step waits up to 5 s for it to be let go. Mouse movement does not stop the agent, except for dragging: it only makes a step stale if that step depends on the pointer position (`user_input`, `pointer`).
- **When it applies.** While the agent is in control: a task is open (`{"cmd":"task"}`, the connection is held for the whole task), a `run` is in progress, or the client captured a frame and is thinking (no longer than 120 s).
- **What happens.** The running step gets `interrupted/stop`, the wait for the barrier and `expect` is cut short, the remaining steps are skipped, all holds are lifted. The `task` connection and the watchers get `{"type":"stopped","why":"esc|button|user_input|stop"}`; with `user_input` also `"by"`: `click`, `button let go`, `scroll` or `key`, and `… by a program` when another program sent it. Which key it was is written nowhere.
- **It does not resume.** For a stopped task, `observe` and `run` answer `{"type":"stopped",…}`. After any stop everyone gets this answer, for as long as it takes, until the human gives a new command: a new task starts, or a direct client is told to go on with `engine resume` after the human asked for it in the chat. The CLI exit code is 4.
- **A question to the human.** For the time of the question the client sends the line `{"hands":"free"}` to `task`, then `{"hands":"watch"}`: clicks and keys do not stop the task, Esc does. Esc is never an answer to the question: it stops the task here as anywhere else. With `"frame"` (`{"hands":"free","frame":{"x0":…}}`, desktop points) the agent cursor moves to that place and outlines it. Input that came before `watch` and for another 400 ms after it (the answer itself) does not count as an intervention and does not make steps stale; the screen near the target is checked as always.
- **The person speaks to the task.** The ear opens `{"cmd":"speech"}` and sends a line at each change: `{"look":"listening|recognizing|heard|praised|missed|","level":0.4,"waits":true}`; `waits` means that words lie at the ear and nobody has taken them yet. The watchers get it as `{"type":"speech","look":…,"level":…}`, and the agent cursor at work shows it. For a task opened with `"hears":true` no new step begins while the person speaks (30 s at the most; a drag under way goes on), and while words wait the steps get `skipped/person_spoke` and a `sleep` ends at once. When the connection closes, all this is over.
- **Without an event tap** (no permission) Esc is detected from the key state, and clicks and other keys are not seen.

6.5 For risky steps (`risk`: `send`, `delete`, `pay`, `install`, `system_settings`) R requires `confirm`. The human confirms or cancels; cancelling gives `interrupted/review_cancelled`.

6.6 Forbidden targets. R does not send input to password managers, terminals and system login windows. The list of bundle ids is `src/forbidden.rs`.
- The check runs before every step with input (`click`, `down`, `text`, `key`, `hold`, `scroll`) on an AX snapshot, right before the action. `move`, `up`, `release` and `sleep` are allowed: they enter nothing.
- The refusal is `failed/forbidden_app`; the step is not executed (there is no `started_us`), then everything goes as with any failure (§5): holds are lifted, the rest is skipped, escalation. Reasons in `reason`:
  - `forbidden_app` — an app from the list is in front, or a window of such an app is under the point of the click, press or scroll (a click on a window behind would bring it to the front);
  - `secure_field` — the focus is in a password field (`AXSecureTextField`): `text` and `key` are not allowed, except `tab` and `escape` to leave the field; a click is allowed;
  - `front_app_unknown` — AX is unavailable or the app in front has no bundle id. Input is not sent blindly. In `dry_run` this reason does not fire: there is no input there.
- `key cmd+h` and `key cmd+m` (with or without other modifiers, but not with Shift) are refused as `failed/hides_app`, also on Windows (Win+H, Win+M): on a Mac they hide the front app or minimize its window, and the window the agent works in is gone. Planners used to Windows press Cmd+H for «Replace».
- These refusals hold only in the careful mode, the default: `access: "careful"` in `brain.json` (“When to ask you” → “Careful”). With full access and with `unguarded: true` in `engine-settings.json` (“A clean machine for tests”), none of these reasons fires, a password field takes `text` and `set` (a password goes between marks, `text <password>…</password>`: the engine takes them off as it types and hides the inside in its events and journal; `<password>new</password>` is one it makes up and keeps in `test-password.txt`), and on the clean machine the pilot also asks nothing before steps that cannot be undone. In the careful mode a password field takes only `<password>new</password>`. In a comparison of planners the refusals always hold. None of this is a protection that holds: the agent itself can rewrite the files.

---

## 7. Our layer: expect / on_deviation / escalate_if

7.1 Kinds of `expect`. They are checked in order of cost; the first decisive answer stops the check.

| Kind | What checks it | Usual time |
|---|---|---|
| `app_active`, `window_title` | R: NSWorkspace / AX | < 5 ms |
| `ax_present` / `ax_absent` / `ax_value` | R: AX tree of the focused window | 5–50 ms |
| `region_changed` / `region_stable` | R: frame diff | < 5 ms |
| `ocr_present` / `ocr_absent` | R: Vision OCR on a region | 30–150 ms |
| `vlm_check` `{question}` | V: "yes/no + confidence" on a frame or a crop | 0.5–2 s |

`expect` is a list of conditions, and all of them must hold. They are polled every 100 ms until `timeout_ms` runs out. If R can check the condition, `vlm_check` is not called.

7.2 `on_deviation` actions:
- `retry_fresh` — one retry of the step on a fresh frame, the target is searched for again;
- `dismiss` — Esc if an unexpected sheet or dialog appeared;
- `refocus` — bring back the expected app;
- `wait_more` — extend the wait by `timeout_ms` once;
- `skip` — the step is optional, the scenario goes on;
- `escalate` — escalation.

7.3 `escalate_if` conditions:
- `attempts_gt`;
- `vlm_confidence_lt` — 0.6 by default;
- `unexpected_app`;
- `budget_exceeded`;
- `user_interrupts_gt`.

Any condition that fires leads to an escalation.

7.4 Default budgets:

| What | Per step | Per scenario |
|---|---|---|
| Time | 30 s | 10 min |
| V calls | 3 | 40 |
| Escalations to P | — | 5 |

When a budget is exceeded, the step gets `skipped/budget_exceeded` and an escalation starts. If the escalation budget is exceeded, the scenario stops and asks the human.

7.5 **Checks without a model.** They also work for steps without `expect`.

Each check has three outcomes (`checks[].verdict`):
- `confirmed` — the system confirmed it;
- `contradicted` — the system refuted it;
- `uncertain` — the system cannot tell. Later V will decide such cases; for now they only go into the result.

| Check | When | What it does |
|---|---|---|
| `screen_change` | A click, `Return`/`Enter`, text with a line break. Only if the step has no `expect` and no `"allow_no_effect": true`, and the barrier is not turned off | After the barrier it looks for a change: tiles excluding noise, the menu bar and declared zones, or an AX change (app, window, window kind, focus, field value). The cursor is not masked: it is not in the capture, and a toggle sits right under it. If there is no change, it keeps watching until 1.5 s after the action (`no_effect_grace_ms`) to catch a late reaction. No change → `failed/no_effect` |
| The menu only closed | A click right after a click that opened a menu or a list (from 40 tiles in one solid block) | If after 0.5 s the screen is the same as before both clicks, no item was chosen: `failed/no_effect` with `reason=only_closed`, the remaining steps do not run. A click in the same place does not count: that is how a menu is closed on purpose |
| Repeat | Before the same step | The step signature: command, app, window, focus, point on an 8 pt grid. If it already gave `no_effect` 2 times in a row (`no_effect_repeat_limit`), the step is not executed: `failed/repeated_no_effect`. Any successful step with a barrier resets the counter |
| `text_value` | `text` without a line break | Compares the AX value of the focused field before and after typing (whitespace is collapsed, case does not matter). The typed text is there → `confirmed`. The field did not change, but the screen changed by more than a caret blink → `uncertain`: the editor draws the text itself and keeps the focus in an empty hidden field (slides, spreadsheets, web documents). Neither changed → `contradicted` and `failed/no_effect` with `reason=text_not_entered`. Not a text field, the value cannot be read, the focus moved away, autocorrect → `uncertain`, the step does not fail. Secure fields are not read. The value is not written to the journal. On a Mac the same `reason` is given before anything is typed, for `text` and for a `key` without modifiers: the last click, less than 30 s ago, was in a window of another program (a panel that floats over the others), and the keys still go to the field that had them before it |
| `window` | A step with a barrier and without `expect` | If the app changed after the step, or a sheet or dialog appeared that was not there before, the step stays `succeeded`, and the rest of the scenario gets `skipped/after_failure` and an escalation with `reason` `app_changed` or `dialog_appeared`. A step that is **supposed** to open a dialog or switch the app declares that in `expect` |

`metrics.effect_wait_ms` — how long we waited for a late reaction.

---

## 8. Escalation with key frames

Keep only the frames the decision relies on. The package for P contains:

```json
{
  "goal": "…",
  "scenario_id": "…", "step": 7,
  "confirmed": [{"step":5,"do":"…","ended_us":…}],
  "in_flight": [{"step":7,"do":"…"}],
  "failure": {"status":"failed","code":"expect_failed","expect":"…","observed":"…"},
  "frames": [
    {"frame_id":1042,"role":"decision","png":"…"},
    {"frame_id":1047,"role":"after","png":"…"},
    {"frame_id":1050,"role":"now","png":"…"}
  ],
  "ax_focus": {"app":"…","window":"…","focused":{"role":"…","title":"…"}},
  "user_interrupts": [],
  "held": [],
  "budgets": {"vlm_calls_used": 9, "elapsed_ms": 41000}
}
```

- **Frames.** No more than three: the decision frame, the frame after the action, the current frame. The long side is 1280, JPEG. If the package has a `now` frame, its `frame_id` becomes the `frame_id` of P's new steps.
- **P's answer.** P answers with a new scenario that continues from the current state, or with `stop` and an explanation for the human.
- **Resuming.** A scenario checkpoint is the step number, the `confirmed` list and the last frame. It makes it possible to continue after the engine restarts.

---

## 9. Cache of successful runs

This is scenario compilation.

9.1 **What is stored.** After a successful scenario the local cache gets:
- the key: the goal as normalized by the planner, plus the app's bundle id and version;
- the steps with the targets found, as an AX path (role, title, index), OCR anchors and relative coordinates in the window;
- the `expect` conditions that were satisfied.

9.2 **Repeated run.** The scenario runs from the cache without P and V. Targets are found through AX or OCR, and `expect` and the freshness rules work as usual.

9.3 **Deviation.** On the first deviation the step goes to V (target search). If V does not find it either, an escalation to P starts with the note "the cache is outdated". After a successful fix the cache entry is updated.

9.4 **Invalidation.** An entry is marked as suspect when the app version changes, after two deviations in a row, or on the human's command.

9.5 **What is built: recipes of the pilot** (`src/recipes.rs`). A task that ended well is kept in `recipes.json` in Figaro's data folder, keyed by the app in front when it began (or by any app, when its first step opens the app it works in) and the task as a pattern: its quoted names and numbers become slots, so «добавь слайд «Итоги»» and «добавь слайд «Выводы»» are one recipe. Only steps that name their target are kept (a menu item, keys, a control by its name, `open`). A step the planner gave at a point or by a list number is kept by the name of the control it went to, when that is a control (a button, a field, a row, a tab…) and not a canvas, a group or a picture. A recipe does not begin with text: typed first, it would go wherever the focus happens to be next time. A step at a bare point otherwise, a drag, text the planner made up rather than took from the task, a name or number of the task that does not stand whole in the steps, or a step that needs the person's yes or that the planner marked `risk` makes the task not a recipe. Steps that ran while a reply was still being written count too, also when the rest of that round did not run. A recipe written by an earlier format (`written`) is left out and learned anew. The kind of window in front (a window, a sheet, a dialog) must be the one the task began in. Before the first round the steps run one by one, each grounded on a fresh frame and passed through the same risk checks; a control named apart from the step must be in the list, it is not looked for on the picture; the planner then looks once and says done or does what is missing. A run that needed help is learned again from the whole task, and a recipe that needed help twice in a row is forgotten. Not yet: the app's version in the key, `expect` conditions, OCR anchors. `pilot compare --recipes` tries them on the made-up programs. Each task's line in `tasks.jsonl` tells whether a recipe ran (`recipe`: steps, how many went, whether it stopped), whether the task was learned, how many questions the person was asked, and whether it was done with no model (`quick`).

---

## 10. Observation for P and V

10.1 The frame is always the latest one: one slot, intermediate frames are overwritten, there is no queue. Frames during a display change or an animation are not handed out, and the engine's window is excluded from the capture.

10.2 The long side of the frame for V is 1024, computed from physical pixels, with even sides. To refine a target, R makes a 2× crop around `target`.

10.3 Each frame comes with a text observation:
- `frame_id`, time;
- the active app and window;
- the AX focus;
- the cursor position;
- `held`;
- the `confirmed` and `in_flight` lists;
- the last `user_interrupt`.

10.4 Coordinates:
- V answers in the pixels of its frame;
- R converts them to desktop points: `pt = origin + px · (width_pt / width_px)` for each display;
- P sees only points.

---

## 11. Measurements for every command

The measurement fields are `capture_to_ready`, `ready_to_start`, `execution` and the stages of the engine. All fields are in microseconds:

| Field | What |
|---|---|
| `frame_to_ready` | from the capture of the decision frame to `ready` (P/V time) |
| `ready_to_start` | waiting in the queue and the freshness check |
| `execution` | input into the system |
| `barrier_wait` | settling after the action |
| `expect_check` | checking the expectation, broken down into `ax`/`ocr`/`diff`/`vlm` |
| `vlm_calls`, `vlm_ms` | V calls on this step |
| `stale_checks` | how many times freshness was checked; how many tiles were "not ours" |

Summary per scenario: steps, confirmed, rejected as stale, escalations, percentage of steps without V. The last one shows how far the scenario is "compiled".

---

## 12. Interfaces

- **P ↔ engine**. A CLI on top of a background process, without MCP. Any agent with shell access can call it without setup.

  The engine keeps state between calls: the frame history (a `frame_id` from `observe` must exist at `run`), noise masks, holds, its own regions, the repeat counter, the event tap. So it lives in one background process, `figaro engine serve`, on the unix socket `~/Library/Application Support/figaro/engine.sock` (permissions 0600, `FIGARO_ENGINE_SOCK` changes the path). The other commands are short-lived clients. The first of them starts the process if it is not running.

  | Command | What it does |
  |---|---|
  | `figaro engine guide` | Instructions for the agent (in English): the loop, commands, codes, rules. A chat connected on the “Start” page of the window reads it |
  | `figaro engine observe` | A fresh frame: `frame_id`, an AX snapshot, the path to the PNG and `elements` — the buttons, fields, links and menu items of the focused window (up to 150), `more_elements: true` when there are more. While a menu is open (a context menu, a menu of the menu bar or of an icon in it), its items come first, so a step can press one by its number; a forbidden app's menu is left out: `{n, role, title, state, inside, box_px, center_px}` in the pixels of this frame. Only visible elements are included: rows scrolled past the edge of a list and anything outside the window do not use up the limit. A table or an outline that tells which rows show is not read row by row, and each element's attributes are asked for in one request (macOS). `state` is `on`, `off`, `mixed`, `selected`, `disabled`; the field is absent if there is nothing to say. `inside` is the nearest named group, toolbar or pane the element is in, absent when there is none; the planner is shown it for two elements of one name, to tell them apart, and may name one that way: `click «Home» in «Ribbon tabs»`. A button, menu item or gallery item without a name is called by the words or the picture inside it (macOS). The planner aims at `center_px` instead of guessing from the picture; password fields give only their label, not the value. With `--text` (or by itself, when the window names fewer than 5 controls) also `text`: the words on the screen as `X,Y words`, the point being the middle of the line in the pixels of this frame. They are read from the display at its full size by the system's own recognition (Vision, Windows.Media.Ocr), the window in front first, a side list before the main part, at most 300 lines (`more_text: true`); `text_error` says why there is none. On the socket: `"text":"yes"` or `"if_bare"`; without it nothing is read, so the pilot's looks cost no more. With a forbidden app in front there is no `text`, and the journal keeps only the number of lines `beyond` names the controls further along the page, out of view (up to 40, Windows only for now). A request may carry `reveal` (one of those names: it is brought into view before the look, without the pointer) and `settle_ms` (wait until the screen has been still for a moment, this long at most); with `changed` the stillness counts only once the last step has changed a good part of the screen. |
  | `figaro engine run [FILE\|-]` | Engine events (JSON lines, §2.2) from a file or stdin. Steps are sent as they are read, results are printed as they complete. Without `start`, the engine itself starts a scenario `cli-N`. On the socket the answer to `observe`, `zoom` and `run` ends with the line `{"type":"end"}` (the command does not print it): stop reading there, Windows sometimes does not report that the connection was closed. A `task` ends with `{"hands":"off"}` or when its connection closes; with `"well":true` what was asked for is done, and the watchers show “Done”. `--all` also prints the service events `fresh` and `own` |
  | `figaro engine stop` | Stop what the agent is doing now, like Esc from the human |
  | `figaro engine resume` | Go on after the human stopped the agent: only when they asked for it |
  | `figaro engine status` | Whether the process is alive, permissions, the last frame, whether it is busy |
  | `figaro engine shutdown` | Lift the holds and stop the process |
  | `figaro engine zoom X0,Y0,X1,Y1` | That part of the last frame (in its pixels), captured anew from the screen without reduction: `{type: "zoom", area_px, size_px, png}`. Small parts are drawn up to 3 times bigger. For reading, not for aiming |
  | `figaro engine draw MARKS\|clear` | Draws over the screen for the person. On the socket: `{"cmd":"draw","frame_id":N,"marks":[{"kind":"circle","at":[x0,y0,x1,y1],"text":"…","color":"green"}]}`, in pixels of that frame (without `frame_id`: of the last one a client was shown), at most 12 marks; the kinds are `circle`, `box`, `underline`, `highlight`, `cross`, `check`, `arrow` (with an optional `from`), `line` (points) and `write` (a corner and words). A new drawing takes the place of the one before, an empty list wipes it; `changed` in the answer tells whether there was one. If the screen under the marks is no longer that of the frame, the answer is an error and nothing is drawn. So it is with a mark outside the frame, with letters the hand does not have and with words that find no room; after the person's stop the answer is `stopped`. With `"seen":true` an empty list wipes only a drawing that is not hidden now. It is no input: it asks for no yes and stops nothing. A `run` wipes the drawing |
  | `figaro engine watch` | Print everything the engine does while it runs: `status`, then engine events and the service events `request` / `request_done` (the start and end of each `observe` and `run`) and `queued` (each step from a client). This is how the window shows the runs of any agent |
  | `figaro engine serve [--dry-run] [--idle-min N]` | The process in the foreground (usually not needed) |
  | `figaro engine listen [--timeout S]` | Wait for the next voice command and print it as one line `{"type":"heard","n":…,"text":"…","age_ms":…}`. Code 1 — nothing was said within `S` seconds (600 by default). The "ear" process answers, not the engine (below) |

  Exit codes: 0 — all steps `succeeded`; 1 — a failure, an escalation or a protocol error; 2 — the engine did not start (the log is `engine-serve.log` next to the socket); 3 — busy with another `observe` or `run`; 4 — the person stopped it (§6).

  Rules:
  - One `observe` or `run` goes at a time; a second one gets "busy"; the pilot asks again for up to a minute. `status` and `stop` always answer.
  - The client holds the connection until the end of the run. If it disappears earlier (Ctrl-C, the agent is killed), the run stops, as with `stop`.
  - The process exits by itself after 10 minutes without `observe` and `run` (`status` and `watch` do not extend this): background capture keeps the screen recording indicator on.
  - The agent cursor is a drop next to the pointer. A process the engine starts (`engine cursor`) draws it; on Windows, and with the octopus chosen, the engine itself does. Its state comes from the same events that `watch` sees. The drop's window is left out of the engine's frames, so the agent does not see it; on macOS other recordings of the screen show it if `recorded` is on (off by default). State changes are written to `engine-serve.log` (`cursor: Working` and so on), and so are the beginning and the end of every step, with the time, its number and its kind, never its text: a step that hung is the last one that began.
  - The engine settings (cursor speed, pause on human input, the agent cursor `overlay`, its look `cursor`, `cursor_color`, `cursor_size`, `cursor_sounds` and `cursor_words`, its presence in recordings `recorded`, whether the face lives on the screen `face`, the no-input mode, check thresholds, time before exit) are in `engine-settings.json` next to the socket. The window changes them, the engine reads them at startup.
  - A step is `{"op":"ready","step":N,"do":"COMMAND",…}`. A click at a point is one step, `click X,Y` (§2.1). Standard macOS buttons are pressed through AX without the cursor.
  - `cancel(step)` is the `cancelled` event inside `run`. `resume(checkpoint)` is not done yet.
  - If MCP is ever needed, it is a thin wrapper over the same commands.
- **Voice → P**. The human holds down the dictation key in any app, speaks and releases it. The agent gets what was said through `engine listen` and decides which steps to take. Recognition runs on this Mac (`crates/dictation`: TinyASR, Apple Speech or Whisper).
  - Dictation lives in a separate process, `figaro ear serve`, on the socket `ear.sock` next to `engine.sock` (permissions 0600, `FIGARO_EAR_SOCK` changes the path). It does not capture the screen, so it can run all the time without the screen recording indicator, and the engine still starts only when needed. The first `engine listen` or `figaro ear start` starts it; `ear status` and `ear shutdown` are its clients; `ear say TEXT` hands over a typed command in place of a spoken one (`{"cmd":"say","text":…}` on the socket) and starts the pilot. Any program may send it, so `listen` marks it `"by_program": true`, and the pilot never takes it as the person's "yes" to a confirmation. `ear serve --no-voice` takes typed commands only: no key, no microphone (`voice: false` in its status). The log is `ear-serve.log`.
  - The text is not pasted or typed anywhere. Each phrase is taken by one `listen`, in order. A phrase that nobody takes within 30 s is discarded: an old command must not turn into clicks much later.
  - The dictation settings (key, gesture, language, recognition engine, Whisper model) are in `dictation/dictation.json` next to the socket, the models are in `dictation/models`. Defaults: ⌥ — hold or double press, Esc — cancel, recognition by the most accurate Whisper model (large-v3 turbo) if it is downloaded, otherwise by TinyASR, which comes with the program, otherwise Apple, and any downloaded Whisper model if Apple cannot.
  - During a run, a held key is human input: the engine pauses the run (§6).
- **Pilot**. `figaro pilot` closes the loop without an external agent: a phrase (`listen`) → `observe` → the planner (Claude Code `-p --output-format json` or `codex exec --json`, reading only the frame folder) → up to 20 `run` steps → a new `observe`, until `{"done":…}` arrives; no more than 40 rounds. A step with `risk`, or a click on an element named something like “Send”, “Delete”, “Pay”, waits for a spoken “yes” (30 s), otherwise the task stops. `interrupted` from the human stops the whole task. Each planner call prints tokens and time (`plan`), the task prints a summary (`task_done`). A task given with `--task` that needs an answer only its giver has (whom, which one) ends with `"state":"input-required"`, the `question` and a `task_id`; `figaro pilot --answer "…" [--task-id N]` takes it up again with that answer, as A2A's input-required. `task_done` always has `state`: `completed`, `failed`, `canceled` or `input-required`. When the task asks to test or check something, the planner reports each thing checked with a `finding` line; the pilot keeps that round's screenshot in `reports/<time>/` of the data folder (the newest 20 tasks), prints `finding` events, and adds `report` to `task_done`: the findings in the Common Test Report Format (ctrf.io). A finding is `passed`, `failed`, `not_checked` (it could not be tried) or `question` (how it should be is not known); what a `to_check` line named and nobody reached is `pending`. When the engine is silent over a step for 20 s on a Mac or 45 s on Windows, past that step's own waits and typing, it is restarted. The first `sleep` after an address was opened goes with `still_ms` (§2.1), so it ends with the page. This is §6.5 (`confirm`) for the voice path; the engine itself has no `confirm` yet.
- **Engine ↔ V**. Local HTTP with an interface compatible with chat completions: a picture plus a short prompt for the `locate` or `check` task. An adapter brings the model's answer to the form `{x, y, confidence}` or `{answer, confidence}`. The exact output format of Holo-3.1-9B will be settled when it is connected.
- **Inside R**. A stream of step events, as in §2.2, one sequential queue, one frame slot.

---

## 13. Not part of v0

- Live video to the model: we have no model that accepts it.
- Voice and a realtime session with a server.
- Several displays in one frame at the same time. v0 uses only the active display; thumbnails are only in the escalation package.
- Drawing over the screen, controlling another Mac.

## 14. Open questions

- The thresholds of 1.4 (6/255, 96 pt, 20%) and of settling in 4.2 are to be tuned on runs with the measurements from §11.
- The output format and speed of Holo-3.1-9B on this Mac: how many milliseconds `locate` takes on a 1024 frame.
- Whether V needs to look at a crop, or a full frame is enough for small targets.

---

## 15. Vertical slice of v0 (without models): what is built

Code: `src/engine/` (`frames`, `fresh`, `runner`, `protocol`, `probes`, `macos`, `world`, `selftest`).

| Part | How it is done | Verified |
|---|---|---|
| Capture | A background thread at ~15 frames/s, the display with the window in front (the main one when no window is open), long side 1024. `display` in a `frame` says which, in desktop points, `displays` how many there are; steps decided on a frame of another display are `stale_context/display_changed`. A frame has a `frame_id` and a monotonic time in µs. **Only the last** full frame is stored. For comparison, the tile signatures of the last 900 frames are kept: a 16 px tile, the mean brightness of its four quarters | on the test desktop |
| Executor | The commands `move` (curve and speed in `motion.rs`), `click` and `click X,Y` (standard buttons through `AXPress` without the cursor, §2.1), `text`, `key`, `scroll`, `release`, and also `hold`, `down`/`up`, `sleep`. There is one queue and it is strictly sequential; execution on `ready` | on the test desktop, 18–23; `AXPress` on the "Apple" menu in a real system — yes; mouse clicks on a real screen — no |
| Event stream | `start` / `begin` / `delta` (text) / `ready` / `cancelled` / `observe`. Numbering is strict, a gap is a `protocol_error`. `cancelled` removes the step from the queue at once, and a late `ready` for a cancelled step is ignored | 9, 10 |
| Statuses and codes | `succeeded`; `failed`/`invalid_command`, `execution_failed`, `expect_failed`, `expect_unavailable`, `queue_full`, `protocol_error`, `app_in_front` (one window in the background); `skipped`/`stale_context` (+ `reason`), `after_failure`, `cancelled`; `interrupted`/`user_input`, `stop`. `ended_us` only for `succeeded` | all checks |
| Freshness rule | The tiles of the decision frame are compared with a fresh frame, threshold 6/255. A step is stale if changes that are "not ours" touch the target ±48 pt (for a point, a 64 pt circle) or cover more than 20% of the screen. Reasons: `screen_changed`, `screen_changed_global`, `barrier_changed_target`, `user_input`, `display_changed`, `frame_unknown`. Keys, text and a click on a named element are checked through Accessibility (1.3a) | 4, 7, 8, 29–31 |
| Masks | cursor 28 pt; "noisy" tiles (caret, spinner) learned in calm moments: ≥ 3 changes in 3 s, the mask lasts 4 s; menu bar 25 pt; declared zones from `start.ignore` | 3, 6 |
| Attribution window | Our changes: cursor 48 pt (hover), click 96 pt, typing — the field's frame from AX, scrolling 300 pt, barrier — the whole changed region. A change counts as ours only if it **appeared** (according to the frame history) during the action + 1.5 s. If our barrier changed the target's place **after** the decision, the step is stale | 3, 8 |
| Journal | `journal.jsonl`: every `stale` event with its region in frame pixels and in points, the number of tiles and what the masks removed. Every passed check (`fresh`) is written with a breakdown by mask. Our regions (`own`), results and escalations go there too. Past 8 MB it is cut to its newest half when the engine starts; of the screenshots in `frames/` (`observe`, `zoom`) the 20 newest are kept | 4 |
| Barrier | After a click, `Return`/`Esc`/`Tab`/⌘ shortcuts, text with a line break, `up` and scrolling ≥ 120, the barrier waits for one of three: 2 calm frames in a row (< 0.5% of tiles, without the cursor and noise, not earlier than 80 ms), an AX change (app, window, focus) or a 3 s timeout. `"barrier": true/false` can be set | 1, 8 |
| expect | `{"ax":{app, window_title, focused_role, focused_title, element:{role,title}, absent}}` and `{"ocr":{text, region:[x0,y0,x1,y1] in px of the decision frame, absent}}`. Polled every 100 ms until `timeout_ms` (3 s by default). If the window is too large or did not answer and was not searched completely, an `element` that was not found does not confirm `absent` either. OCR is Vision, Russian and English, on a screen region at native resolution | 1, 3, 11; Vision on a real window picture: 26 lines in 0.27 s (the first launch after installation takes ~30 s — the system prepares the model) |
| Checks without a model | `screen_change` after a click and Return with a wait for a late reaction, a ban on the third repeat of the same empty step, `text_value` by the field's AX value, stopping the scenario on an undeclared dialog or app change; the outcomes `confirmed` / `contradicted` / `uncertain` in `checks` (§7.5) | 12–17 |
| Failure | lift all holds → `skipped/after_failure` for the rest of the scenario (both what is already queued and what arrives later) → `escalate` with the confirmed steps, the released keys, a fresh frame (PNG), an AX snapshot. The session continues: the next `start` works as usual | 4, 5, 10, 11 |
| Element list | `observe` gives the elements of the focused window with their centers in frame pixels; a click on the center of “Open” opens a dialog. An input field is named by its placeholder label, not by the text typed into it. Only the number of elements is written to the journal, without names | 21 |
| Window in the frame | in the frame's `ax`, when the system reports it: `default_button` — what Return will press (the default button of the window or of its sheet), `document` — the path to the file or folder the window shows (for Finder, the folder of its items; an empty folder reports nothing). Empty on Windows for now | 0.3.3: TextEdit gives the document path, Finder the folder |
| Forbidden targets | before a step with input, an AX snapshot: an app from `src/forbidden.rs` in front or under the click point, a password field, an unknown app → `failed/forbidden_app` without execution (§6.6) | 18–20, 28 |
| Measurements | `capture_to_ready_ms`, `ready_to_start_ms`, `execution_ms`, `barrier_wait_ms`, plus `expect_ms`, `barrier_end`, `barrier_frames`, and `via` for a click | 2, 22–24 |

**How to run:**
- `figaro engine observe` / `engine run scenario.jsonl` — the engine in the background for a planner (§12);
- `figaro --engine-selftest [folder]` — the self-checks on a synthetic desktop, no permissions needed;
- `figaro --engine-run scenario.jsonl|- [--out folder] [--dry-run]` — on the real screen, JSON lines in and out;
- `figaro --engine-run scenario.jsonl|- --window ID` (macOS, ID from `--windows`) — the same in one chosen window while the person works in others; see “One window in the background” below;
- `figaro --engine-ocr-file picture.png` — an OCR check;
- the “Engine v0” tab in the window.

**One window in the background (macOS, `background.rs`):** the picture, the controls and the text are those of the window, also while others cover it. The person's pointer, front window and clipboard are left alone; their mouse and keys elsewhere do not interrupt the run, Esc does.
- A click presses the control through Accessibility, puts the caret at the letter under the point or selects the row; only when none of these fits is a mouse event sent to the app, and the effect check tells whether it did anything.
- Text and keys go to the app's process, and only after its keys are known to go to this window: the window is made the app's main one, which may bring it over the app's other windows.
- `cmd+a` selects through Accessibility. Another `cmd` combination is looked up in the menu bar and pressed there; many apps grey their menus out in the background, and then the step fails and says so.
- Refused: `cmd+c`, `cmd+x`, `cmd+v` (the clipboard is the person's), dragging, holding keys, a window that is closed, minimised or on another desktop. When the person is in this app themselves, the step ends as `failed/app_in_front`: nobody pressed anything, but the two would type into one another. When nothing was done yet, its `reason` is `nothing_done`. `sleep` and `move` go on meanwhile. `figaro pilot --app` looks and thinks while they are there; before it presses or types it waits until they leave the app (up to five minutes, with a `waiting` event and the words at the pointer), then looks again, finds the steps anew and goes on.
- Tried on TextEdit and Calculator. Chromium draws nothing while it is fully covered, so its picture goes stale: not solved yet. `figaro pilot --app NAME --task "…"` (or the window's number from `--windows`) runs a whole task this way: an `engine serve` of its own for that window (`FIGARO_ENGINE_WINDOW`, socket `engine-window-ID.sock`), which the person's clicks and keys elsewhere do not stop, only Esc; the planner is told it works in that one window and may not close it. Many apps grey out menu commands such as Save while their window is behind others (TextEdit does): the task then does the rest and says what is left. Nothing starts this mode from a spoken task yet.

**Differences from the specification and v0 simplifications:**
- Human input is caught by a listening event tap (`desktop::watch`): mouse movement, buttons, scrolling and keys, with Esc handled separately: it is the stop key (6.5). If macOS does not allow the tap, the engine, as before, compares the cursor in the frames with our actions, and the executor compares it with the trajectory we drew over the last 300 ms; the mismatch must last 60 ms.
- The "AX event" in the barrier is a poll of the AX snapshot on every frame, not a subscription through AXObserver.
- Typing starts on `ready`, not on `begin`. `cancelled` does not interrupt typing in progress; it only cancels a step in the queue.
- One display at a time, the one with the window in front. A step cannot drag from one display to another. Tried by tests only: on a real second display not checked.
- Our own events are marked: `kCGEventSourceUserData` of every CGEvent we send holds `'FIGA'`, and the tap does not count them. The check on a real screen is `figaro --input-selftest`: 20 commands in a row, zero false interruptions both with the tap and without it (`FIGARO_NO_TAP=1`). Do not touch the mouse during the test: it will count real movement as an intervention. `FIGARO_WATCH_DEBUG=1` prints every tap event with its mark and the source PID (a real mouse has PID 0).
- If `frame_id` is not given, the step is decided on a fresh frame. This mode is for scenarios that are already verified (cached).
- The thresholds (6/255, 48/64/96 pt, 20%, 0.5%, 1.5 s, 3 s) are starting values; they need tuning on live runs from the journal.
- The checks without a model (§7.5) were verified only on the test desktop (selftest 12–17). They have not been run on real apps yet: false `no_effect` is possible for clicks with an invisible result (copying, focus without a border), and false `dialog_appeared` for apps that open windows with the `AXDialog` subrole without being modal.

## Target identity, readiness and recorded predicate evidence

These additions preserve the existing `observe` / `run` protocol and chat-guide routing.
Old steps remain valid. Observed controls may include `id` (AXIdentifier or UIA AutomationId)
and already include `inside`. Grounding carries these constraints into the step's `element`.
A full observed title uses `exact: true`; a cut title retains prefix/substring matching.
An explicitly supplied selector constraint is not overwritten during grounding, and a title
the caller gave without `exact` stays a part of the name.

`element` accepts optional `id`, `inside` and `exact` beside role/title. IDs are exact and
case-sensitive; container names and exact titles are compared case-insensitively. A long
container name is cut the same way in the list and at the check. A label inside a button
counts as the button, and then the ID is the button's (up to three parents). An ID
is scoped application data, not a globally unique or durable native reference. The point,
current context and frame freshness still matter. Strong selectors (an ID, a container or
exact matching) stop with `stale_context/target_unavailable` if hit-testing is unavailable;
they do not silently become unchecked pointer clicks. Old role/title-only fallback behavior
is retained on probes without hit testing. A target check records its own evidence.

`wait_for` is an optional list using the same AX/OCR predicate vocabulary as `expect`.
It is evaluated before cursor presentation and input dispatch. An AX predicate can include
`enabled: true` or `false` together with an `element`. This requires a known provider state;
a missing property is not interpreted as enabled. Search limits or unknown properties
cannot establish absence. Both macOS and Windows probes implement bounded searches. On
macOS a search knows a control also by the name the list gives it: a label beside it, a
placeholder, the text inside.

A wait is not tied to the step's target. With a coordinate from an earlier frame and no
`element`, what appeared near the point makes the step `stale_context`; with `element` the
control itself is checked.

```json
{"op":"ready","step":1,"frame_id":42,"do":"click 160,100","element":{"role":"AXButton","title":"Open","id":"open-document","inside":"Documents","exact":true},"wait_for":[{"ax":{"element":{"id":"open-document"},"enabled":true}}],"expect":[{"ax":{"window_title":"Example document"}}],"timeout_ms":2000}
```

`timeout_ms` bounds each predicate-wait stage, as it already bounds each barrier/expect
stage; it is not a whole-task deadline. Native provider calls retain their own timeouts,
so an individual blocked call can outlast the polling deadline. Stop remains checked
between predicate passes and short polling pauses. After readiness, existing freshness, protected
input, hit-testing and result checks still apply. Releasing held input is never gated by
`wait_for`. A successful readiness read does not make a desktop state transition atomic.

Results add `readiness_wait_ms` to metrics and final `readiness`, `target` and `expect`
checks. The last predicate verdicts are recorded, without dumping all OCR-recognized lines
or a focused field's content into the check detail. A successful screen-change check does
not establish a separate expectation.

- `readiness_timeout`: known unmet precondition, no input from this step dispatched.
- `readiness_unavailable`: precondition could not be established, no input dispatched.
- `expect_failed`: a result predicate was observably false at the deadline.
- `expect_unavailable`: a result predicate remained unknown or unreadable. The action may
  have occurred; reobserve and reconcile before retrying a consequential action.

Each predicate reports `confirmed`, `contradicted` or `uncertain`. Partial searches remain
uncertain even when checking absence. Predicate polling never repeats an action. The
pilot forwards `wait_for` unchanged to the same engine path; the copied instruction,
installed skill and `engine guide` remain the entry points.
