# Changes

What a person notices in each version. Every pull request that changes something for the person adds its line under “Unreleased”, and the same line in Russian at the same place in [CHANGELOG.ru.md](CHANGELOG.ru.md); `scripts/changelog.sh` does the rest.

## Unreleased

Figaro is no longer stopped by keys that do nothing, and waits its turn when another agent works on the screen. Searches on a site and pages of the system settings open at once.

### New

- “Search YouTube for …”, “search for … on Google Maps” or “open the Wi-Fi settings” is done at once, without asking the AI: YouTube, Google, Yandex, GitHub, Wikipedia and Google Maps; Wi-Fi, Bluetooth, display, sound, battery and storage. In all five languages. (Mac and Windows)
- “Open …” is understood in Spanish and French too without asking the AI.

### Better

- Figaro sees whether a switch in Windows' own settings is on or off, and turns it without guessing. (Windows)

### New

- The octopus thinks in three new ways: it scratches its head under a question mark of dots, meditates in the air with dots flying round its head, and squeezes dots together and lets them open into a ring. It takes another one with every thought, and changes it when a thought is long.
- From 15 December to 14 January the octopus is dressed for winter: it wears a red nightcap, sometimes peels an orange while it thinks and eats it slice by slice, and when your task is done snow falls, settles on the hat and is shaken off. “How it works” → “Its cursor” → “Winter look” turns it off.

### Fixed

- Shift, Ctrl or Alt pressed alone, a change of the keyboard's language, the volume and media keys and Caps Lock no longer stop Figaro's task. If you hold Ctrl or Shift, Figaro waits with its click until you let go. (Windows)
- When another agent is using the screen at that moment, Figaro waits up to a minute for its turn instead of giving up the task.
- The sounds of dictation no longer fall silent after Figaro has run for several days. (Mac)
- A report about a problem now tells whether a click, a scroll or a key stopped the task, never which key.
- A menu Figaro opens or chooses from in an older program, as in Registry Editor, no longer stops its own task with “you clicked or pressed a key”. (Windows)
- In a short task Figaro no longer says “done” before it has seen what its last click or key did: if the program asks something or shows an error, it finishes the work first.
- Asked to read something and also do something with it, “read this letter and archive it”, Figaro does both, and no longer stops after telling what it read.
- The Stop button now also stops a task that works in one window in the background, and such a task has an icon of its own in the menu bar while it runs. (Mac)
- Working in the background, Figaro no longer opens other programs in front of you, and no longer copies or pastes through a menu, so what you copied stays yours. (Mac)
- Esc pressed in another program no longer stops a task that works in one window in the background: there it stops only with Ctrl+Esc, the Stop button, or Esc in the very program Figaro works in. (Mac)

## 0.4.36 - 2026-12-29

Figaro shows you things right on the screen, asks before every risky step, and stops at once when you press Esc.

### New

- Figaro can show you things by drawing on the screen: ask “where do I put the phone number?” or “circle the largest order”, and it circles the place, draws an arrow and writes a few words by hand next to it. It presses nothing, your clicks go through the drawing, and the drawing goes along when you scroll. Esc or “erase it” wipes it off.
- When only you can do a step, a password, a code, a window of the system or a button that does not react to Figaro, it circles that place, says what to do there, waits, and goes on when the page changes or you say “done”.
- The line to type in now comes out above, in the middle of the screen, and not at the pointer. It is short, light or dark as your system is, grows with the text and has one button: microphone, send or stop.
- With the line on the screen a small field stays there, one word and a microphone wide. Click it, and the line opens; a cross puts it away until you call it again.
- While Figaro listens there is a button that ends the recording, and a cross that throws the phrase away.
- You see your words while you are still speaking, in the line or at the pointer.
- The line on the screen and the key with the cursor now tell the same things in the same words, and never in two places at once.
- Words at the pointer, answers and the button “Go on” are now on Windows too.
- While Figaro works, your command stays in sight beside a button that stops it. When Figaro's cursor is the octopus, the field steps aside and the octopus comes out at your pointer; Esc or the word “stop” stops it then.
- Questions look the same on Mac and Windows: the buttons “Yes” and “No”, and a line with a microphone to answer in.
- Enter says “yes” to a question and goes on with a stopped task, as on a Mac. (Windows)
- Esc stops the whole task at a question too. Before, it only said “no” to that one step, and Figaro went on another way. To refuse just the step, say “no” or click “No”.

### Better

- “Careful” is now the default: Figaro asks before every risky step and keeps out of terminals, password managers and password fields until you give it full access in “How it works” → “When to ask you”. If your settings already say “Full access”, they stay as they are.
- Figaro's answers are short and plain: one or two sentences, the result first, without paths, web addresses and names of keys, unless you asked for them.
- After a command typed in the line, the program in front gets the keyboard back in the same place, so what was selected can be deleted or opened. (Windows)
- Figaro presses the Delete key where it means Delete, and not Backspace: files are deleted from the keyboard. (Windows)
- Before deleting, Figaro asks in words, “delete what is selected, for good”, and not by the names of keys. After your “yes” it answers the system's own question about the same files itself.
- When Figaro says which files it moves, it names the folders as you see them, “Downloads › Documents”, not as paths.

### Fixed

- On a busy or slow computer Figaro no longer takes a page that is still moving for one that has stopped.
- After Esc the next task no longer stops at its first click, with “you clicked or pressed a key” when nobody did.
- “Done” is seen at the end of every task that went well, also when Figaro thought for a while after the last step.
- The octopus shows hearts only when you thank or praise it. At the end of a task it just nods.
- “Enough” said in Russian, and “enough, thanks” or “stop, please” in every language, stop the task at once.
- Figaro no longer says “the reply is written, shall I send it?” when the text did not go into the field: it puts that right first, then asks.
- After your “no” Figaro just says what it did not do. It no longer calls that a failure and does not offer to go on.
- When a click into a panel over the other windows did not move the caret there, Figaro no longer types into the program behind it: it stops and looks again. (Mac)
- A text of several lines goes into a page's field in one step. (Windows)
- A click on a file in a folder now selects it instead of opening it. (Windows)
- A long question from Figaro is shown whole, on several lines, instead of being cut off after the first words. (Windows)

## 0.4.35 - 2026-12-28

On Windows you can now film Figaro at work and show it in a call.

### New

- You can film Figaro at work or show it in a call: turn on “Show it in screen recordings” under “How it works”, and its cursor is seen in a recording and when you share your screen. With several displays it blinks there. (Windows)

### Better

- “Show it in screen recordings” now says what to record: the screen or an area. A video of one window does not have Figaro's cursor.

## 0.4.34 - 2026-12-28

Figaro turns speech into text at once, right after the installation.

### New

- Speech recognition now comes with Figaro: English and Russian work at once, with no download, no internet and no key, and the words are there a moment after you let go of the key. For Spanish, French and Romanian it downloads a model of about 35 MB. If Whisper, Apple or a service recognizes your speech now, that stays, and the new one is under “Dictation”.

### Fixed

- Quiet speech is no longer cut off at the beginning and the end of a recording before Whisper hears it. (Mac)

## 0.4.33 - 2026-12-28

Figaro asks you far less, goes to the page you have open already, and sees the screen also when macOS does not tell which program is in front.

### Better

- With “Full access” Figaro asks far less: what follows from your task it does at once, and it asks only before a payment, a deletion for good, or a message or post you did not ask for.
- Going on with an earlier task, Figaro takes into account what you asked for there and does not ask about it again.
- One “no” no longer turns every later step of the task into a question.
- With “Full access” Figaro no longer asks about each folder you did not name: the second model checks that the task needs it.

### Fixed

- Figaro no longer opens a new tab for a page that is open already: it goes to that tab, also when another agent starts a new test. The pages of a program on this computer (localhost) stay in one tab. (Mac)
- Figaro sees the buttons and fields of the program in front also when macOS does not tell which one it is. (Mac)

## 0.4.32 - 2026-12-28

Figaro works faster on web sites, listens to you while it works, and its cursor can be an octopus, if you choose it.

### New

- Figaro's cursor can be an octopus: it reaches for the buttons with its arms, types with them, and rolls while a page is scrolled. Turn it on under “How it works”, and choose its colour and whether it is heard. The cursor you know stays the usual one.
- The octopus comes in three sizes, and on a Mac a small bubble beside it says what it does. It drags with two arms, and a right click looks different from a plain one.
- Dragging on a page has no pause of up to a second in the middle any more, and Figaro’s cursor holds on to what it drags until it is put down.
- When Figaro moves files, looks into a folder or opens a program without the mouse, its cursor says so, and the octopus juggles the sheets. It takes no longer than before.
- Say “well done” or “thanks for your help”, or stroke the octopus with the pointer, and it is glad. A kind word alone no longer starts a task.

### Better

- Speak to Figaro while it works, and it stops its steps to listen and goes on by your words at once. Before, it first finished the steps it had begun, a long pause included.
- After you stop Figaro, Enter goes on from the same place and Esc closes the note. If you type something of your own first, Enter stays yours.
- With the octopus Figaro presses sooner: it checks a button it knows by name while its cursor is still on the way, and once more before the press.
- With the octopus chosen, the octopus itself stays to ask, to answer and to offer to go on, instead of giving way to the face.
- On web sites Figaro does several steps at a time: it opens a menu and chooses in it at once, and waits less after a click.
- When you ask Figaro to test a site, it goes through it as you would, by its menus and links, remembers the values it saw to compare them later, and does not go over everything again before the report.
- Figaro goes on in a program it has just opened without stopping to think again, scrolls straight to what it looks for, and reads what it needs on the way.

### Fixed

- Opening an address in the browser no longer asks for your confirmation when the page has a “Send” button.
- An honest result such as “there is no such button, I did not press the other one” is taken as it is, not written again several times.
- A Russian request with one Romanian name in it is answered in Russian.
- What a click has just opened, a menu or a dialog, is found at once: Figaro no longer looks for it on the picture from before the click.
- When Figaro is run from a terminal or a coding agent, macOS asks to let Figaro see the screen, not the program that started it.
- The cursor moves evenly, and there is one of it: the drop goes along with the mouse pointer, without freezing and jumping after it, and there is no second arrow.
- A name typed into a field on a web page no longer loses its first letter.
- On Windows a file is saved under the name you asked for, with no second file under the name the dialog suggested.

## 0.4.31 - 2026-12-26

Figaro waits less: it goes on as soon as a page is ready, comes through a reload by itself, and does not stop while you work beside it.

### Better

- When a page reloads by itself at the same address, Figaro waits for it to come back and goes on from the same step. If something was typed or sent before that, it looks at the result first instead of repeating it.
- Working in one window of a program (`figaro pilot --app`), Figaro keeps looking and thinking while you are in that program yourself, and waits only before it presses or types. Words at the pointer say what it waits for.
- When you ask Figaro to test something, the report tells apart what failed, what could not be checked, what is not clear and what it did not get to; it is written in your language.

### Fixed

- After opening a page Figaro goes on as soon as the page is ready, instead of waiting ten to thirty seconds.
- A step that hangs is noticed sooner: a long pause later in the plan no longer adds to the wait.

## 0.4.30 - 2026-12-26

You choose the keys to speak with, Windows recognizes speech on the computer itself, and the window shows what Figaro is doing step by step.

### New

- Choose your own keys to speak with: press one or several together, in the set-up or on the page “Dictation”, see them light up, and they are the voice from then on.
- On Windows Figaro now recognizes your speech on the computer itself: download a model on the page “Dictation”, and no key and no internet are needed for it. A speech service you have set up keeps working.

### Better

- Once a chat is connected, the window opens on Workspace, with the current phase, observed app, task filters and the actual checks for each step; learned procedures have their own searchable page.
- Named targets keep their observed identifier and container through the final check; steps can wait for a control to be enabled before acting, and expected-result checks report confirmed, contradicted or uncertain evidence.
- The first set-up is simpler: Figaro shows by itself how it works, then come short steps, one thing on each: access, the key to press, how to stop with Esc and where to find Figaro.

### Fixed

- The panel by the clock is even: nothing is cut off, no empty space is left, and a limit is shown only when there is one. (Windows)
- Silence and noise are no longer taken for a command: Figaro says that it did not catch anything. (Windows)
- The panel by the clock says since which day or hour Figaro has counted its usage. (Windows)
- While a model downloads, the words on the button stay readable on the filled part.
- Working in one window in the background, Figaro no longer stops with “you clicked or pressed a key” when you are only in that program yourself: it waits until you go to another one, and says so. (Mac)
- Pages of the browser itself, such as “chrome://settings”, open at once in a new tab. (Mac)
- Opening a program or a page, Figaro sees at once that it came to the front, instead of waiting three seconds, and takes the browser you are looking at now. (Mac)
- A report about a problem now tells whether Codex and Claude Code were found and signed in, so we can see why one does not connect.

## 0.4.29 - 2026-12-26

Figaro waits less between steps, presses the button you name at once, and gives the words on the screen to models that take no pictures.

### Better

- “Open Notes and write …” opens Notes at once, without waiting for the model, and the rest starts sooner. (Mac)
- With Codex, Figaro starts it ahead of the task, so the first step comes sooner.
- Say “stop” and Figaro stops at once, in the middle of its steps or while it is thinking, and now it knows the word in Spanish, French and Romanian too.
- Figaro waits less between its steps: it goes on as soon as the screen is still. (Windows)
- Waiting for an export or a download, Figaro goes on as soon as the words it waits for appear.
- “Press Save” or “click Next” is done at once, without the model, when there is just one such button on the screen.
- When the same steps keep bringing Figaro back to the same screen, it notices and takes another way, instead of spending your limit.
- After saving a file, Figaro makes sure the file is not empty and was really written now, not left from before.
- An agent whose model takes no pictures, such as DeepSeek, can now read the words on the screen and press them, even in a document drawn on a canvas.

### Fixed

- An agent’s first command to Figaro no longer hangs until Figaro’s helper goes to rest. (Windows)
- The servers connected to your Codex no longer start with every task of Figaro.
- The list of your Codex skills no longer goes along with every task, so a task takes less of your ChatGPT limit.

## 0.4.28 - 2026-12-25

Figaro finds Codex inside the ChatGPT app on Windows and asks shorter, safer questions.

### Fixed

- A wait longer than 45 seconds no longer restarts Figaro's engine.
- A link such as https://notes.md/new in a task is no longer taken for a file to save.
- In the careful mode Figaro no longer asks about a step in a terminal or a password manager that it would refuse anyway.
- A question never reads a password aloud: it shows dots instead.
- A question about a very long command shows its start, its end and its length, and waits two minutes for the answer.
- On Windows Figaro finds the Codex that comes with the ChatGPT app, and “Install” next to Codex opens the page that tells how.
- When Codex or Claude Code is not on the computer, Figaro says what to install instead of asking to sign in again.

## 0.4.27 - 2026-12-24

Figaro waits in a call on its own and keeps what it learns on websites.

### Fixed

- In a private browser window Figaro opens addresses in that window, not in an ordinary one.
- Asked to wait in a call, Figaro waits on its own until the talk ends, without asking you to tell it when and without moving the pointer; what it learns on a website is now kept for the next time; and a site such as notes.md is no longer taken for a file to save.
- “Go on” is understood in Spanish, French and Romanian too, and the Start page no longer says Figaro never types into password fields and terminals.
- A long terminal command typed first and run with its own Return goes to the check whole too.

## 0.4.26 - 2026-12-24

With “Full access” Figaro has no limits, and commands in a terminal and actions in a password manager are checked by a second model first.

### Better

- With “Full access”, a paste into a terminal is checked first like a typed command, a very long command is asked about instead of checked, and nothing done in a terminal or a password manager is learned to be repeated from memory.

## 0.4.25 - 2026-12-24

With “Full access” a terminal command is checked by the second model before it runs.

### Better

- With “Full access”, a command Figaro runs in a terminal and anything it does in a password manager are checked by the second model first, as sending and paying are.

## 0.4.24 - 2026-12-24

With “Full access” Figaro has no limits and makes up passwords for new accounts itself.

### Better

- With “Full access” Figaro has no limits: it types passwords, makes up one for a new account and works in terminals and password managers. Terminals, password managers and password fields stay out of reach only in “Careful”, and even there Figaro makes up and types the password of a new account itself.

## 0.4.23 - 2026-12-24

“Send a report” is now in the icon's panel, one click away.

### New

- “Send a report” in the panel of the menu-bar icon (on Windows, of the icon by the clock): one click opens the diagnostics, ready to send, when something goes wrong.

## 0.4.22 - 2026-12-24

Figaro stops less for a yes: a second model checks each risky step against your words.

### New

- Figaro stops less for a yes: a second model checks each risky step, such as sending, paying or deleting, against your own words, and Figaro asks you only when the check holds it back. To be asked every time, choose “Careful” in “How it works” → “When to ask you”. With a model in Ollama or on your own server it still asks every time.

## 0.4.21 - 2026-12-24

A clean machine for tests lets Figaro work without limits on a computer set aside for it, waiting for you to sign in shows plainly, and on a Mac “Turn on” starts the voice right there.

### New

- “A clean machine for tests” in “How it works” → “More”: on a computer set aside for Figaro, such as a fresh virtual machine, it works without limits: it types passwords, makes up one for a new account, works in terminals and asks nothing. The made-up password is in a file of yours, `test-password.txt`; passwords Figaro types are hidden in the logs and in the reports you send. What you said yourself stays in the log as you said it.

### Fixed

- (Mac) “Turn on” for the voice turns it on right there: when the chosen Whisper model is not downloaded, Apple's recognition listens instead, and a permission macOS has not asked about yet is asked for on the spot. Before, it opened Dictation and left you to sort it out.
- While Figaro waits for you to sign in, it says so and shows what you are asked to do. Before, the question was gone after two seconds and Figaro seemed to look and think in circles.
- When a bubble or a dialog covers a button, Figaro is told so and closes it first.

## 0.4.20 - 2026-12-24

On Windows Figaro updates itself with one press and F9 no longer reaches the program in front, and when a site wants a password Figaro waits for you to sign in.

### New

- (Windows) Figaro updates itself with one press, as on a Mac: “Update to X” downloads the new version, checks it, installs it and starts Figaro again.

### Better

- When a site or an app wants a password, Figaro opens that page, asks you to sign in and waits for you, then goes on by itself. Before, it gave the task up. It still never types passwords.
- A task Figaro could not do is marked “did not work”, not “stopped”, and while it has nothing to do it says “Ready for a task” instead of “Waiting”.

### Fixed

- (Windows) F9 held to speak no longer reaches the program in front: before, a browser turned its reading mode on.
- (Windows) Holding the key to speak during a task no longer stops the task.

## 0.4.19 - 2026-12-24

Each project has its own memory and rules you can teach from the command line, and Figaro chooses in drop-down lists on a page without stopping.

### New

- Each project has its own memory: a chat that gives Figaro a task in a project's folder brings that project's rules (FIGARO.md) and lessons, and hears only of that project's earlier tasks. Teach it from the command line with `figaro pilot teach`, for always, for one program or for the project; its own lessons are written in your language.

### Better

- (Windows) The page “Dictation” says when speech cannot be recognized and what it needs: an OpenAI key or another speech service.

### Fixed

- Figaro chooses in a drop-down list on a page without asking: before, it took Return in the list for sending the form and stopped with a question.

## 0.4.18 - 2026-12-24

Figaro learns from what went wrong in a task and does better next time, and on Windows text, keys, opening programs and the window work as they should.

### New

- Figaro learns from its own trouble: after a task where something did not work or you corrected it, it looks back at the task once you have the answer, and writes a short lesson for that program and uses it next time. The lessons are plain files you can read, correct or delete, and a page or a letter cannot plant one.

### Fixed

- (Windows) Text of several lines arrives whole: before, lines after the first could turn into the letter “v”.
- (Windows) Figaro no longer stops with “you clicked or pressed a key” when nobody did: Windows itself sends a key when Figaro presses some buttons.
- (Windows) Figaro no longer sticks for a while in the middle of a task after a step that was already done.
- (Windows) Figaro opens any program by the name it has in the Start menu, and pages of Settings, and brings a program that is open already to the front, instead of looking for it with the mouse.
- (Windows) Opening Figaro again brings its window to the front instead of opening a second one.
- (Windows) The shortcuts on the desktop and in the Start menu, and the installer, have Figaro’s face instead of a blank icon.
- The page Access says who is asked for the latest version: figaro.md, not GitHub.

## 0.4.17 - 2026-12-24

Figaro can work in one program's window while you keep using the screen, a chat's answer to its question now reaches the task, and on Windows the window opens without OpenGL.

### New

- (Mac) Figaro can work in one program's window in the background while you keep using the screen: your pointer, keys and front window stay yours, and only Esc stops it. A chat starts it with `figaro pilot --app TextEdit --task "…"`.

### Fixed

- (Windows) Figaro opens its window on a computer without OpenGL, such as a virtual machine or a remote session, and says why if it cannot open, instead of doing nothing.
- A chat's answer to Figaro's question reaches the task that asked it: before, the task was forgotten as soon as it stopped to ask.

## 0.4.16 - 2026-12-23

Figaro remembers your tasks for a week, and a chat that gives it a task gets questions and a full report of what it checked; the Start page opens on working from a chat.

### New

- Figaro remembers your tasks for a week, also after a restart or an update: say “go on” to finish one that was cut short, or ask “what did we do yesterday?”. “Forget all” is under How it works → More.
- (Mac) A Figaro built from the sources, as `cargo install` does, makes Figaro.app of itself in your Applications folder and runs from there, so the permissions you give it stay after the next build.
- Asked to test something, Figaro reports each thing it checked, passed or failed, with what it expected, what it saw and a screenshot, so a chat that gave it the task gets a full report back.
- When a chat gives Figaro a task and something is unclear (whom to write to, which file), Figaro asks that chat instead of you, and goes on as soon as it answers.

### Better

- The Start page begins with a card for working from a chat: three numbered steps, the note as the chat will see it and one wide button that copies it, for Claude Code, Codex, Cursor or another agent; the Claude Code and Codex switches and the voice come after.

### Fixed

- Figaro answers questions about what it did before (“why did you publish these, and under which account?”) instead of starting to undo it, and keeps your last five requests in full for 12 hours, not three for 10 minutes.

## 0.4.15 - 2026-12-23

Figaro tells apart two buttons of one name by the group each is in, and leaves a document unsaved, with no copy, when you say not to save it.

### Fixed

- When the task says not to save, Figaro chooses Don't Save if the app asks, and makes no copy of the open document.
- When two buttons on the screen have one name, such as two «Home», Figaro is told which group each is in and presses the one it meant.
- (Mac) Figaro finds by name more buttons that have only a picture or a caption in them, such as shapes and layouts in a gallery.

## 0.4.14 - 2026-12-23

A calmer set-up in four steps that goes on where it was left, a Listen button on the first page, a stop that holds until your next command, the next page of a site in the tab Figaro already has, and apps it hid or minimized brought back by name.

### Better

- The first page has a Listen button: press it, say the command, press Done (or the key). It works like the microphone of the panel.
- (Mac) The set-up is four steps: hello, how to give commands (voice by Apple, more accurate voice by Whisper, or text only, with where each goes), access with one “Allow access” button that leads through every request of macOS, and the first command tried right there. The step of the AI comes only while none that works is chosen; the step about Esc is gone, its rule is on the step of access.
- (Mac) The step of the voice is calmer: three even rows with a round mark at the right of the chosen one, the language spoken in one row that opens a list, and one short line on where the voice and the text go. The step of access says only what to press for each request.

### Fixed

- (Mac) Figaro no longer presses Cmd+H or Cmd+M, which hide the app it works in; it takes find and replace from the menu.
- (Mac) An app that was hidden or minimized, or runs without being installed, comes back when Figaro opens it by name.
- After you stop Figaro, it does nothing at all until your next command: before, ten seconds later another program could make it act again.
- A task you continue after a stop goes on from what is on the screen, and its result is checked there: before, it could type the numbers again and report a result it had not seen.
- Tasks shows each command once, with its words, its steps and what came of it: the answer or why it did not work. A stopped one says “You stopped the task” and has a button to go on.
- “Listens” on Tasks says “No access” until the microphone is allowed: before, it could say “Yes” while Figaro could not hear.
- (Mac) «Turn on» for the voice opens the page where the missing piece is: Access for a permission, Dictation when there is nothing to recognize speech with (no Whisper model), AI providers when nobody thinks. It used to open Access even with every permission given.
- The set-up no longer chooses who thinks for you: nothing is marked until you press one, and the step says which of them are ready on this computer.
- (Mac) Turning the voice on in Tasks no longer forgets which AI and which way to give commands you chose.
- (Mac) The set-up does not choose for you how to give commands either: no way is marked until you press one, and an AI counts as chosen only when you pressed it there, not when a setting was changed in the menu.
- Once the set-up is gone through, the settings list no longer offers it; it can be run again from How it works → Few people need this.
- The first page starts with the voice: which key to hold and what to say to try it, or that the voice is off, with a button to turn it on. Claude Code and Codex come after it; the note for another chat program opens only when asked for, and the page says a chat on a website cannot control the computer.
- (Mac) Allowing access no longer puts two windows with instructions on the screen at once: macOS's own request comes first, and the small window beside System Settings comes only if the switch is still off a few seconds after they open.
- The set-up goes on from the step it was left on after Figaro is quit and opened again, and “Set up step by step” opens the first step that is not finished, checked against the access really given.
- (Mac) Going back from the step of the voice no longer switches it to Apple's recognition and hides the download of Whisper.
- The set-up says “Ready” only when the AI works, the speech model is here and access is given, with a voice and without one; otherwise it says what is missing and offers the button that fixes it (download the model, finish access, or another AI that works, never switched to by itself).
- (Mac) “Everything is allowed” is no longer shown while macOS still needs Figaro restarted to see the screen: the step says “Restart Figaro to finish” and comes back after the restart.
- (Mac) The set-up asks which language you speak when Apple recognizes it, and tells honestly how the key works: held, or from a double press to the next press.
- (Mac) fn shows its globe on the key in the set-up instead of stripes, and is no longer offered there unless it is the key held now.
- (Mac) VoiceOver can read the window: its buttons and the words of every step of the set-up.
- The first step of the set-up has the language of the program beside its cross, and “As in the system” now takes the first of the system's languages that Figaro speaks: with German, then Russian, it is Russian, not English.
- On a Mac, Figaro no longer opens a new browser tab for every page: the next page of the same site opens in the tab it already has. Your own tabs are left as they are.
- After “back” or “forward” said in a browser, Figaro reports it in your language, not in English.

## 0.4.13 - 2026-12-23

Figaro makes real double and triple clicks, keeps the spaces a text begins with, chooses menu bar items by their names again, does a task the way you name it, checks a numbered task step by step before it says it is done, and gives a chat clear instructions with the program's path.

### Better

- The instructions for a chat now say what the chat can do with Figaro and how: hand over a whole task, or look and click itself, and what to do when a permission is missing. They also say where the program is on this computer, in case the chat's shell does not find the command `figaro`.

### Fixed

- Steps that choose an item of the menu bar by its names (File > New, Edit > Undo) really work: in 0.4.11 and 0.4.12 the engine refused them as unknown, and the planner, told to prefer them, lost a round on each.
- When a task asks for a double or triple click, Figaro makes a real one instead of two single clicks, so a word is selected and replaced, not typed into twice.
- When you name the way to do something (a double click, a button, a menu, a drag), Figaro does it that way, and says so if it did not work instead of quietly taking another.
- Text that begins with a space is typed with it.
- A drag that was left half-done no longer stops the next click with “Mouse button is already held”.
- A task written as numbered steps is checked step by step before Figaro says it is done, so a step it skipped is noticed and done.
- `figaro version` (or `--version`) prints the version instead of opening the window.

## 0.4.12 - 2026-12-22

Figaro has its icon again on the Mac and comes as a disk image to drag into Applications, installs programs and sorts files in the folders you name without asking twice, understands a yes said in your own words, and goes on by itself when its engine or a system window stops it.

### Better

- The window opens on a new “Start” page that leads with the main way to use Figaro: from a chat with Claude Code, Codex or another agent. Step 1 is the instructions to paste into the chat, with one Copy button (or a switch for Claude Code and Codex); step 2 is examples of tasks to write there. “Figaro in a chat” is gone from the list.

### Fixed

- The instructions for a chat no longer carry the full path of the program on your computer: Figaro makes the command `figaro` by itself (on a Mac a link in `~/.local/bin`, on Windows its folder on your PATH), and the chat is told just `figaro`. Chats switched on before learn it by themselves.
- The “Update to …” button at the foot of the list stands on its own background with a line over it, instead of floating over the rows.
- (Mac) Figaro has its icon again in Finder, the Dock and Launchpad; a copy updated from an older version shows it too.
- (Mac) Figaro comes as a disk image: open it and drag Figaro onto the Applications folder next to it.
- Figaro no longer asks for a yes before “Send to Back” or “Send Backward”: they only change the order of shapes.
- When a system window of macOS (a request for access to a folder, a password prompt) stops a task, Figaro waits for it to close and goes on, instead of giving up.
- When Figaro's engine stops answering in the middle of a task, Figaro restarts it within a minute and goes on, instead of waiting without end.
- What a task cost now includes the model calls that ended without a reply.
- When Figaro asks for a yes, an answer that gives leave in other words ("you have my permission", «даю разрешение», «можешь») counts as a yes; before, anything but a plain "yes" was a no.
- On a Mac, what Figaro heard no longer runs over the edge of its plate: long words end with “…”, and a click on them opens the whole text.
- Figaro no longer asks before moving, renaming or putting into the Trash files in a folder you named: it shows what it changed, and “Put back as it was” still undoes it.
- When you ask Figaro to install a program, it starts the installer and presses “Install” without asking you again.
- On Windows the mouse pointer no longer blinks while Figaro looks at the screen.
- An AI agent you connect to Figaro starts the task you gave it at once instead of first asking you for a yes.
- Figaro asks fewer questions: it looks into folders of your home without asking, opens “Save as”, “Open” and “Print” without a yes, and presses Return in a Windows dialog without asking when the button it presses is safe.
- Figaro asks for your yes again each time a familiar task has a step that cannot be undone, and before a keyboard shortcut the model thought risky unless the app's menu clearly shows it is harmless.
- A task repeated from memory with other names and numbers puts each of them in its place, and no step of it is left out. Tasks remembered by version 0.4.11 are learned anew.

## 0.4.11 - 2026-12-22

Figaro does familiar tasks faster from memory, chooses menu commands by name, and stops less often to ask about open documents and harmless shortcuts.

### New

- Figaro remembers tasks that went well and does them again from memory, also with other names or numbers, asking the model only to check the result.
- Figaro chooses commands from an app's menu bar by their names, such as File → New, without looking for them on the screen or moving the pointer.

### Fixed

- Figaro no longer stops a task to ask about a keyboard shortcut the model thought risky when the app's menu shows that the shortcut does something harmless, such as adding a slide.
- Figaro no longer stops to ask whether to save or close a document you had open when it makes a new one. It opens the new one in its own window; when the app holds one document at a time, it first saves a copy of yours, with all its changes, to Documents/Figaro/Recovered and says so. Your own file is never overwritten.

## 0.4.10 - 2026-12-21

Figaro keeps working on its own more reliably: fixes from a full review of the program, stricter confirmations, and no more files or processes piling up.

### Fixed

- Only a clear yes confirms: “let's wait”, “later” or “ok, what is it?” no longer count as one, and a yes in Spanish, French or Romanian is understood.
- Figaro asks before deleting something for good (“Delete Immediately”, “Delete and Notify”), publishing a post or transferring money, and before opening the Windows Run box. It no longer opens Script Editor or Automator.
- A rule to remember for every later task is kept only when you asked for it yourself, not when another program sent the words.
- A short command such as “scroll down” works right after you stop a task: before, for ten seconds it said it did not work.
- “Close the note” no longer quits all of Notes: a phrase quits an app only when it names the app itself.
- When Figaro takes up an earlier task on its own, it asks again before sending or deleting: a “send” said hours ago no longer counts as your yes.
- A stopped task shows “go on” in Spanish, French and Romanian too, and a stop for a long run or a used-up limit is no longer shown as a failure.
- Opening the typing line right after you speak no longer throws away the phrase being recognized. (Mac)
- When the microphone restarts in the middle of a phrase, Figaro no longer types an earlier part of it instead of what you said.
- Steps done while the model was still writing are told to it once, so it no longer thinks text was typed twice.
- The part that listens no longer ends itself while it recognizes a long phrase on a slower Mac.
- Figaro no longer fills the disk over time: it keeps only its 20 latest screenshots and cuts its logs when they grow large.
- Settings are saved whole: if the computer turns off while saving, the old settings stay, and a key is never left empty or open to others.
- Figaro no longer leaves finished helper processes behind, such as the voice that reads answers aloud.
- A single step never waits longer than 30 seconds, whatever the model asked for.
- The menu bar icon no longer rereads the whole task log several times a second while nothing changes. (Mac)
- Holding the dictation key records at most 10 minutes, as on the Mac. (Windows)

## 0.4.9 - 2026-12-21

Figaro speaks five languages, installs on Windows with shortcuts, and no longer grows in memory on a Mac.

### New

- Figaro's window, panel and questions speak Spanish, French and Romanian too, as on figaro.md. It follows the system's language, or choose one in “How it works” → “Language of the program”. You can also speak Spanish and French to it: choose the language in “Dictation” → “Language you speak”.
- Windows gets an installer beside the zip: it puts Figaro in the Start menu and on the desktop, for you alone and with no administrator rights, and the shortcuts open it without a console window.

### Better

- On Windows, Figaro checks for a named control inside the pane under the pointer and can locate a unique visible label with Windows OCR.
- The pilot can prepare the screenshot while reading window controls and skips the Windows animation wait after rounds without actions.
- When an app asks whether to save a document you had open, Figaro presses Cancel and carries on in a new window instead of stopping to ask you; your document stays as it was.
- Figaro answers in text until you turn on “Answer aloud”: a new copy no longer speaks by itself.

### Fixed

- Figaro no longer eats memory while it runs: the part that listens for the key and draws the cursor grew to several gigabytes in minutes; it now stays at tens of megabytes. (Mac)
- A language chosen in the window shows at once in the whole window, and "What has changed" follows it: before, part of the window stayed in the old language until the mouse moved.
- Choosing the calm pace turns on "Show what it is doing" too, so the agent's cursor is really there: before, the pace promised to show where it clicks while the cursor stayed hidden if that switch was off. (Mac)

## 0.4.8 - 2026-12-21

Figaro starts working sooner and runs faster: short commands need no model, and the first steps begin while the model is still writing.

### New

- When a menu is open, a context menu or one of the menu bar, Figaro sees its items and can choose one, instead of only the window under it. (Mac)
- Short commands happen at once, with no wait for the model: “scroll down”, “a little more”, “next tab”, “back”, “reload”, “zoom in”, “copy”, “paste”, “undo”, “press command shift T”, and “again” right after one of them.
- “Close this”, “what is this?”: Figaro knows where your mouse pointer is when you give the task.
- Every release comes for Windows as well: its archive is on figaro.md beside the Mac one, and a Windows copy learns of a new version the same way.

### Better

- Figaro reads a window's buttons and fields faster, and a long list costs it only the rows on the screen, so busy windows are seen whole more often. (Mac)
- The model gets the screen at one size on every display: on a 1920-px monitor a round sends less than half the picture it did and the answer comes sooner.
- On Windows Figaro presses buttons, check boxes, tabs, links and list items without moving the mouse, sees the whole page in Chrome, Edge and Electron apps, never waits long for a program that hangs, does not let other programs split a double click in two, and presses keys like = or / where your keyboard layout has them.
- A spoken task starts sooner: when you stop speaking and still hold the key for a moment, Figaro is already recognizing what you said, so the text is ready about as soon as you let go. If you say more before letting go, the whole phrase is recognized as before. (Mac)
- With Claude Code or Codex thinking, Figaro starts on the first steps while the model is still writing the rest of them, instead of waiting for the whole answer. A risky step, a question or anything unclear still waits for the whole answer as before.

### Fixed

- A task is taken up again from your own words, such as “finish what I asked” or “you did not finish”, also when Figaro had called it done or another phrase came in between.
- A short phrase is no longer written down in a language nobody spoke: a Russian command of three seconds came out in Icelandic (Whisper on a Mac, no language chosen).
- Dictation no longer ends with "The microphone stopped working" on the first press of the key when the microphone fails the moment it opens: it is started again once and the dictation goes on. (Mac)
- Only you can say "yes" to a risky step: a click on "Confirm" or Enter that another program sends, a press through Accessibility, and `figaro ear say` no longer confirm anything. The "yes" by voice, by mouse and keyboard, and in the plate works as before.

## 0.4.7 - 2026-12-21

Codex plans again with its newest version and with any ChatGPT plan, and Ollama's model downloads with one button.

### New

- Ollama's model that sees the screen downloads with one button in the window, with its progress, instead of a command for a terminal.
- When your ChatGPT account does not have the model set in Codex, Figaro takes one the account has and shows which, instead of sending you to a settings file.

### Fixed

- Dictation no longer says "No microphone found" on the first press of the key when the microphone is there: the microphone is looked for a few times before giving up, so one press is enough. (Mac)
- Planning with Codex works when the model set in Codex's own settings is not offered to your ChatGPT account: the planner takes one the account has, the same one the window shows, instead of failing with "model not supported".
- Planning with Codex starts again with Codex CLI 0.179 and later; if Codex stops while starting, Figaro tells what it said.
- A task is no longer stopped at once by the click or the Return that sent it; Esc still stops it at any moment.

## 0.4.6 - 2026-12-21

Figaro hears and answers in Romanian, and diagnostics say why a task failed.

### New

- Romanian: it can be chosen as the language you speak, Figaro answers in it when spoken to in it, and on a Mac reads the answer in a Romanian voice if one is installed.

### Fixed

- Diagnostics now say why a task failed: what the planner or the engine answered, why the planner was asked again, and what stopped the task.
- Codex and Ollama no longer get a green tick when they cannot think: Figaro says that Ollama has no model that sees the screen, or that your account does not have the model set in Codex, and offers a button to put it right.

## 0.4.5 - 2026-12-21

Diagnostics go with one button, and Figaro brings itself back when a background part of it hangs.

### New

- “Send diagnostics” is now one blue button at the top of “About”; after it the number shows in the same place with a button to copy it. What goes can still be opened under it.

### Fixed

- After a failed step lets the mouse button go, the model's planned "release the button" no longer fails and costs a round.
- “The last task” in diagnostics is left out when its page is older than the last task done, instead of sending an old task as if it were the last.
- A background part of Figaro that spins on a full processor core for three minutes now ends itself and starts again, so Figaro comes back instead of staying frozen. (Mac)

## 0.4.4 - 2026-12-21

A new version shows by itself as a green plate in the window, and Figaro presses stickers in Telegram.

### New

- The “Figaro in chat” page reads as steps: switch on the chat, write the task naming Figaro, and a separate set of instructions to paste into another agent.
- A new version shows by itself: a green “Update to X” plate at the foot of the settings window; one press installs it.
- “Send” in “Send diagnostics” is now a blue button that stands out.

### Fixed

- Figaro clicks buttons that an app wrongly calls inactive, such as stickers in Telegram, instead of refusing them; if a click changes nothing, it says so.

## 0.4.3 - 2026-12-21

Figaro moves itself to Applications when opened from Downloads, and a key or token can be pasted into its window.

### New

- Opened from Downloads, Figaro offers to move itself to Applications and starts from there; the downloaded copy goes to the Trash. (Mac)

### Fixed

- Pasting works in Figaro's window: a key or a token copied elsewhere goes in with Cmd+V (Ctrl+V on Windows). The “Copy” buttons and the links in the window work too.

## 0.4.2 - 2026-12-21

Send us diagnostics in one press when Figaro works badly; a used-up limit is told once, and permissions stay on.

### New

- “About” → “Send diagnostics”: when Figaro works badly, send us its logs in one press, with what went wrong in your words. You choose what goes and can look through it first; keys, mail addresses and your name are taken out, and we keep it 30 days. From the command line: `figaro report --send`.

### Fixed

- A switch you turned on in System Settings stays on: pressing “Allow” a second time no longer removes Figaro from the list. If Figaro is opened from Downloads, the “Access” page asks to move it to Applications first. (Mac)
- When Claude or Codex is out of its limit, Figaro says so once and tells you to choose another to think, instead of repeating it for every phrase you said meanwhile.

## 0.4.1 - 2026-12-21

Figaro works in Word and other apps on every version of macOS, and speaks Russian in a Russian voice.

### Fixed

- On a Mac whose system speaks another language, Russian answers are read by a Russian voice, not with an English accent.
- Figaro no longer refuses every click and key when it cannot read which app is in front, as happened with Word on some versions of macOS: it reads the app the way that version of macOS writes it, or asks the system by the window in focus.

## 0.4.0 - 2026-12-21

Figaro gets its name, speaks English and Russian, works faster and checks its own work before it says “done”.

### New

- “About” has the address to write to us, hello@figaro.md, with a button that opens a letter.
- `figaro help` says in one screen what the program does from the command line, with examples; `figaro pilot --help` says how to hand over a whole scenario and what comes back.
- Updates come from figaro.md, not from GitHub.
- With Codex thinking a round takes about half as long and fewer tokens: Figaro keeps one Codex conversation for a task instead of starting Codex anew each round.
- With Codex thinking, the panel shows how much of the ChatGPT plan's limit Figaro took, like it does for Claude.
- Figaro for the command line only: `curl -fsSL https://figaro.md/install.sh | sh` puts it in place with the command `figaro`, and `figaro allow` gives it the rights it needs.
- Choose how to talk to Figaro under “How it works”: by a key and its cursor, with nothing left on the screen (the default), or through a small plate with its face that you drag where it is out of your way. Either way it is in one place at any moment. Press ⌥⇧Space (Ctrl+Alt+Space on Windows) to type, paste or speak without opening the program.
- Speak while Figaro works to correct the task, without starting it again.
- Figaro is ready as soon as you open it: its icon by the clock and the key to speak no longer wait for the first typed command. (Windows)
- A new window: a list of pages with a search, every setting says in a line what it does, and a change is kept at once.
- On Windows Figaro has an icon by the clock, with a panel like the one under the menu bar icon on a Mac: what it is doing, reading answers aloud, who thinks, the Claude limit, and buttons to open, set up or turn it off. The key you hold to speak is chosen under “Dictation” (right Alt, right or left Ctrl, F9), and the pointer shows when it listens.
- Give the spoken answers any voice: OpenAI, another service with the same request, or your own server. Enter the address and the key on the page “Spoken answers”.
- The program is now called Figaro. Your settings move over by themselves. On a Mac, give the permissions once more: for macOS it is a new program.
- English and Russian: the window, the questions, the answers and the commands.
- The first start leads you step by step: who thinks, how to stop Figaro and, on a Mac, the voice, the permissions and the key to hold. Any step can be skipped.
- No microphone, or you would rather not speak? Type the command in the window or in the plate with Figaro. Figaro also says when there is no microphone. Figaro's questions can be answered in text too.
- A panel under the menu bar icon, with a living Figaro: which key to hold, answers aloud or in text, who thinks, and one bar with your Claude plan: Figaro's part and the other sessions'. (Mac)
- Choose who thinks: Haiku, Sonnet or Opus in Claude Code, Codex, or a model on your own computer through Ollama. Ollama is for simple commands only.
- Say “remember…” and Figaro keeps your rule for a program and follows it next time.
- A task that was cut short can be taken up from the same place: say “go on”.
- Give tasks from a chat in Claude Code or Codex: one button connects it.
- Figaro finds a new version itself and installs it with one click. (Mac)
- You can film Figaro at work: turn on “Show it in screen recordings” under “How it works”. (Mac)
- Sorts files without dragging them about: “sort my Downloads, throw away the installers”. You see the list of changes and say yes first; one button puts everything back. On Windows take files out of the Recycle Bin yourself.
- A debug mode that keeps a page about each task: what Figaro saw, what it did and where the time went. Off by default.

### Better

- Noise is no longer taken for a command, and an unclear phrase no longer comes out in a foreign language. (Mac)
- Shorter waits between steps, and faster typing and cursor.
- A chat (Claude Code, Codex) hands a scenario of many steps to Figaro whole, and Figaro carries it out with its own fast loop; the chat can also come up with the scenario. “Figaro in a chat” shows an example.
- A long task no longer gets dearer with every round: every 10 rounds Figaro begins a new conversation with the model instead of sending all earlier screenshots again. And when it says “done” but admits that a part was left as it was, it goes back and does it.
- A long scenario of many minutes runs to the end by itself: there is no more “too many steps, say go on” after a couple of minutes.
- Simple tasks take about half the time: less is sent to the model, and there are fewer rounds between steps and at the end. Words drawn in a document, such as an empty title, are clicked at once. (Mac)
- “Open” and “close” a program happen at once, also when you ask politely or the name was heard differently. The program itself asks about unsaved work. (Mac)
- “Done” is said only when the screen or the saved file, in the format you asked for, proves it. If something is not proven, Figaro says what.
- Fewer questions: Figaro asks before sending to people, paying or deleting, and no longer over harmless buttons.
- Reads small print by looking closer.
- Sees the buttons and fields inside browsers and apps built on them. (Mac)
- Sets sliders and switches and opens sections without moving the pointer. (Mac)
- Fills in a field, or chooses in a pop-up list, in one step. Passwords are still yours to type.
- Checks what is under the pointer before it clicks. (Windows)
- Uses less of your plan: instructions are no longer sent again at every step.
- The menu bar icon shows what Figaro is doing: waiting, listening, thinking, working or done. (Mac)
- To allow access, press “Allow” and turn on the switch next to Figaro: a small window beside System Settings says where. An outdated entry no longer gets in the way. (Mac)

- Presses the button that was meant: by its name, not by a point beside its neighbour.
- Goes on with its plan when the screen moves a little, instead of stopping to think it over again.
- Asks less about style and colours, and no longer goes back to look at a switch it has already checked.
- Opens a page in the browser you are looking at, or in the one you name. (Mac)

### Fixed

- In a long scenario a step the model wrote with a note in brackets, such as `click 100,128 (Slide 10)`, is carried out instead of refused, and a scroll over a list that has just moved no longer cuts the following steps short.
- Pressing Return in Word or Excel no longer waits for your “yes” because of the feedback button in the corner. (Windows)
- The erase key of a calculator no longer needs your “yes”.
- An English request to the program in English is no longer answered in Russian.
- The first look at a busy app built on a browser no longer takes up to half a minute. (Mac)
- One command no longer presses a button twice when a program answers late. (Mac)
- Dragging starts and ends exactly where it should.
- No key stays held down after a failed shortcut.
- Figaro follows the window to a second display. (Mac)
- English speech is recognized on a Mac set to Russian, if Figaro is set to English. (Mac)
- Return works again for “yes” in a question after other keys were pressed. (Mac)

## 0.3.0-beta.1 - 2026-12-19

The first trial version, for a Mac with Apple Silicon: say what you need, and it does it with the mouse and the keyboard.

### New

- Hold a key, say a task, let go: the program works in your apps by itself.
- Speech is recognized on your Mac.
- Claude Code or Codex does the thinking, on the plan you already have.
- Long tasks of many steps, such as a whole slide deck.
- It asks before it sends a message. Press Return for yes and Esc for no, or answer aloud.
- Esc stops the work at any moment. You can also click the icon in the menu bar.
- The program's own cursor shows where it clicks and what it types.
- Answers aloud.
