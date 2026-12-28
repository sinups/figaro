<p align="center">
  <a href="https://figaro.md"><img src=".github/assets/banner.png" width="860" alt="Figaro: you talk, Figaro clicks and types. An open-source AI agent for Mac and Windows"></a>
</p>

<p align="center">
  <a href="https://github.com/sinups/figaro/releases/latest"><img src="https://img.shields.io/github/v/release/sinups/figaro?label=release&color=c9480f" alt="Latest release"></a>
  <a href="https://crates.io/crates/figaro"><img src="https://img.shields.io/crates/v/figaro?color=c9480f" alt="crates.io"></a>
  <a href="https://github.com/sinups/figaro/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/sinups/figaro/ci.yml?branch=main&label=checks" alt="Checks"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="License: Apache 2.0"></a>
  <img src="https://img.shields.io/badge/macOS%20%7C%20Windows-555" alt="macOS and Windows">
</p>

<p align="center">
  <a href="https://github.com/sinups/figaro/releases/latest"><b>Download</b></a> ·
  <a href="https://figaro.md">Website</a> ·
  <a href="#use-it-from-claude-code-codex-or-another-agent">Use it from an agent</a> ·
  <a href="CHANGELOG.md">Changelog</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

# Figaro: an open-source computer-use agent for macOS and Windows

Figaro is an AI agent that controls your desktop. Say what you need, or write it in a chat with Claude Code or Codex, and it opens the apps, clicks, types and checks the result, with your real mouse, keyboard and screen. It is written in Rust and thinks with the model you choose: your own Claude Code or Codex subscription, or a local model.

<p align="center">
  <img src=".github/assets/demo.gif" width="860" alt="Figaro counts in the calculator, writes a note from a web page and sorts files into folders">
  <br><sub>Real recordings, shortened and sped up: the calculator, a note from a web page, files sorted into folders.</sub>
</p>

## What it can do

- **Work in ordinary apps.** It reads the buttons and fields through the system's accessibility interface and looks at the screen where that is not enough, so an app needs no plugin or API.
- **Listen.** Hold a key and speak. English and Russian are recognized on your computer right after the installation, with no internet and no key; Spanish, French and Romanian after a small download.
- **Take whole tasks from your coding agent.** Claude Code, Codex, Cursor or any agent with a terminal hands over a task with one command and gets the result back.
- **Test apps and sites.** Ask it to test something, and it reports each check with what it expected, what it saw and a screenshot.
- **Learn.** A task that went well is repeated from memory, and what went wrong becomes a short lesson for next time.
- **Stop at once.** Esc or the word “stop”, at any moment.

## Install

| | |
|---|---|
| **macOS** 13 or later, Apple silicon | [Download the disk image](https://github.com/sinups/figaro/releases/latest), open it and drag Figaro onto Applications. Signed and notarized by Apple |
| **Windows** 10 or 11, x64 | [Download the installer](https://github.com/sinups/figaro/releases/latest) and run it. It is not signed yet, so SmartScreen warns on the first start |
| **Command line**, macOS | `curl -fsSL https://figaro.md/install.sh \| sh` |
| **From source**, with Cargo | `cargo install figaro` |

Figaro looks for updates itself and checks each one before it is put in place.

Then:

1. Open Figaro and give it the permissions it asks for: on a Mac, Accessibility and Screen Recording.
2. Pick who plans the steps: [Claude Code](https://code.claude.com/docs) or [Codex](https://developers.openai.com/codex) with your own subscription, a local model in [Ollama](https://ollama.com), or a server with an OpenAI-compatible API.
3. Hold the key and say a task, type it in the window, or write it in your agent's chat.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/window-dark.png">
    <img src=".github/assets/window-light.png" width="760" alt="The window of Figaro during a task: observe, plan, act and check">
  </picture>
</p>

## Use it from Claude Code, Codex or another agent

On the page “Connections” switch on Claude Code or Codex, or copy the note for another agent. Then ask in plain words: “Use Figaro to open Notes and write down a shopping list”.

It is a command, not an MCP server, so anything that can run a shell can use it:

```sh
figaro allow                                             # once, on a Mac: the permissions
figaro pilot --task "Open Notes and write a shopping list"   # a whole task; the last line is the result as JSON
figaro engine observe                                    # a screenshot and the controls with their places
figaro engine run steps.jsonl                            # carry out your own steps
figaro engine guide                                      # the full instructions for an agent
```

All commands are in [app/README.md](app/README.md), the protocol of the engine in [app/ENGINE_V0.md](app/ENGINE_V0.md).

## Safety and privacy

Figaro works on your real screen, so it is worth knowing how it behaves:

- **Esc** stops it at any moment.
- Before an action that cannot be undone, such as sending a message, paying or deleting for good, a second model checks that you asked for it, and Figaro asks for your yes when in doubt. The check is a model too, so it can be wrong.
- “How it works” → “When to ask you” has two modes. With **Full access**, the default, it also works in terminals and password managers and types passwords, and the second model checks those steps first. With **Careful** it asks before every risky step and stays out of terminals, password managers and password fields.
- It does not answer the system's own permission requests for you.
- Screenshots go only to the model you chose, and to your own GPU server if you set one up. With a local model they stay on your computer.
- A diagnostic report leaves your computer only when you send it yourself, with keys, mail addresses and your user name taken out.

## Questions

**Is it free?** Yes, Figaro is free and open source. The model that plans the steps is yours: a Claude or ChatGPT plan you already have, or a local model.

**Does it work on Linux?** Not yet: seeing the screen and controlling other apps are written for macOS and Windows.

**Does it work offline?** With a local model in Ollama and the built-in speech recognition, yes. Local models are for simple tasks.

**Which languages does it speak?** English, Russian, Spanish, French and Romanian, in the window and by voice.

## Build from source

| | macOS | Windows |
|---|---|---|
| Needs | Rust, CMake, Xcode command line tools | Rust, CMake, Visual Studio Build Tools |
| Build and start | `scripts/dev.sh` | `.\scripts\dev.ps1` |

`cargo install figaro` builds the same program from crates.io and, on a Mac, makes a `Figaro.app` of it that keeps its permissions: see [app/README.md](app/README.md#with-cargo-install). `scripts/dev.sh` builds `app/dist/Figaro.app` and opens it; the modes `test`, `check` and `pilot` are described in [app/README.md](app/README.md). Nothing in the build or the tests touches your mouse or keyboard.

| Folder | What is inside |
|---|---|
| `app/` | The program: code, `README.md` (running it, the CLI, connecting an agent), `ARCHITECTURE.md` (how it is built), `ENGINE_V0.md` (the engine's protocol) |
| `crates/` | Libraries: the interface language (`lang`), dictation (`dictation`) and macOS permissions (`macperm`), on crates.io as `figaro-lang`, `figaro-dictation` and `figaro-macperm` |
| `scripts/` | Building, checking, translations, the changelog and releases |
| `server/` | Optional, for those with an NVIDIA GPU: livelier voices for the replies and finding a button on the screenshot. The program works without it |

The interface is in English, Russian, Spanish, French or Romanian: the system's language by default, changed in the settings.

## Versions and releases

[CHANGELOG.md](CHANGELOG.md) says what each version brought; the files are under [Releases](https://github.com/sinups/figaro/releases). Up to 0.4.35 Figaro was written in a private repository, so the history of the code here starts with that version.

## Taking part

[CONTRIBUTING.md](CONTRIBUTING.md) says how to report a bug, suggest something or send code. Report a security problem in private: [SECURITY.md](SECURITY.md).

## License

Copyright 2026 The Figaro authors. Figaro is licensed under the [Apache License 2.0](LICENSE): use, change and share it, also in commercial work; keep the notices and mark the files you changed. The Figaro name and logo are not covered by the license. Unless you say otherwise, what you send to this repository comes under the same license.

One folder has a licence of its own: [hearing/](hearing/) is `figaro-hear`, a separate program that turns speech into text, under the [GNU GPL 3.0 or later](hearing/LICENSE). Figaro starts it; nothing of it is compiled into `figaro`.

The libraries it is built from are listed with their licenses in [app/THIRD_PARTY.txt](app/THIRD_PARTY.txt), and `figaro licences` prints the same. The models it can download have licenses of their own; those of the models for a server are listed in `server/models.md`.
