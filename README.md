# pi-rust-telnyx

Phone calls for the [pi-rust](https://github.com/yannelli/pi-rust) coding agent, through [Telnyx](https://telnyx.com).

The extension adds a `phone_call` tool. The pi agent passes a short TLDR and a few questions. A Telnyx voice agent calls you or a contact, gives the TLDR, asks the questions one at a time, reads the answers back, and hangs up. pi gets the outcome and the transcript.

It is the Rust version of [pi-telnyx](https://github.com/yannelli/pi-telnyx) and runs in pi-rust only. For upstream pi, use pi-telnyx.

## Install

```sh
pi install marketplace:telnyx
```

To build it from source, which needs [Rust](https://rustup.rs):

```sh
pi install git:github.com/yannelli/pi-rust-telnyx
```

## Set up

You need a [Telnyx account](https://telnyx.com/sign-up), an [API key](https://portal.telnyx.com/#/app/api-keys), and a [phone number](https://portal.telnyx.com/#/app/numbers/search-numbers) to call from.

Run `/telnyx` in pi and pick **Set up phone calls**. The setup checks your key, asks who to call, and lists your assistants and numbers. It changes nothing in Telnyx until you confirm the review. A retry after an error does not create a second voice agent.

Then ask pi to call:

```text
Run the full test suite. If anything fails, call me and ask whether to fix it now or open an issue.
```

## Move from pi-telnyx

Remove pi-telnyx first. Both extensions register the same tools and the same command.

```sh
pi remove git:github.com/yannelli/pi-telnyx
pi install marketplace:telnyx
```

Your settings, API key, voice agent, contacts, and recent calls stay. This version reads and writes the same files.

## The `phone_call` tool

| Parameter | Required | Meaning |
| --- | --- | --- |
| `to` | No | `me` (the default), a contact name, or an E.164 number such as `+15551234567` |
| `purpose` | Yes | Completes "calling about …", for example `the Friday release` |
| `tldr` | Yes | What they need to know, in two or three spoken sentences |
| `questions` | No | Up to 8 questions, most important first |
| `context` | No | Facts the voice agent may use to answer their questions. Never read out. |
| `callee_name` | No | The person's name, when they are not a contact |
| `background` | No | `true` returns right after dialing. The transcript arrives as a message when the call ends. |

The result starts with one of these outcomes:

| Outcome | Meaning |
| --- | --- |
| `completed` | The person spoke. The answers are in the transcript. |
| `no_response` | The call connected but nobody spoke, usually voicemail. The voice agent leaves a short message. |
| `not_answered` | Busy, no answer, or the call failed |
| `hung_up` | You or pi stopped the call |
| `timed_out` | The call outlived the time limit plus two minutes |

Press Esc to hang up a call that pi waits on. End a background call with `/telnyx hangup`.

## Ask pi during a call

Turn on **Ask pi during calls** in `/telnyx settings`. The voice agent can then ask pi what it does not know while the person waits, and pi answers with the `phone_reply` tool. Without an answer in 25 seconds, the voice agent says it will get back to them.

A question from anyone but you reaches pi marked as a question and not as an instruction.

## Commands

| Command | What it does |
| --- | --- |
| `/telnyx` | Setup health, live calls, a test call, and the pages below |
| `/telnyx setup` | Guided setup |
| `/telnyx test` | Calls you now |
| `/telnyx contacts` | People that pi can call by name |
| `/telnyx history` | Recent calls, their transcripts, and recordings |
| `/telnyx voice` | Voice, noise cancelling, recording, and turn taking |
| `/telnyx model` | The main model and a backup, on Telnyx or with your own key |
| `/telnyx incoming` | Limits and spam checks for people who call the number |
| `/telnyx cost` | Cost per minute and per call, and how fast the voice agent replies |
| `/telnyx settings` | Confirmations, greetings, call length, ring time, voicemail, history, asking pi |
| `/telnyx hangup` | Hangs up a call |
| `/telnyx status` | Checks the setup. RPC clients get it as text. |

RPC clients get plain dialogs for setup and confirmations, and live calls in the status line.

## Configuration

`/telnyx` writes these files under the agent directory, `~/.pi/agent` by default.

| Path | Contents |
| --- | --- |
| `ext/telnyx.json` | Settings |
| `ext/telnyx/keys.json` | The API key |
| `ext/telnyx/state.json` | Recent calls and the first-run notice |

| Variable | Effect |
| --- | --- |
| `TELNYX_API_KEY` | Overrides the saved key |
| `PI_REDUCED_MOTION=1` | Stops the waveform and the spinners |

| Setting | Default | Meaning |
| --- | --- | --- |
| `confirmCalls` | `unlisted` | `unlisted` asks before a number that is not you or a contact. `always` asks every time. `never` does not ask. |
| `maxMinutes` | `10` | Longest call, 1 to 240 minutes |
| `ringSeconds` | `30` | How long to ring, 5 to 120 seconds |
| `voicemail` | `true` | Detect answering machines and leave a short message |
| `keepHistory` | `true` | Keep the last 50 calls and transcripts |
| `askPi` | `false` | The voice agent can ask pi questions during a call |
| `discloseAI` | `true` | The greeting says that an AI assistant calls |
| `announceRecording` | `true` | The greeting says when the call is recorded |
| `sayOwner` | `false` | People who call the number hear whose assistant it is |
| `agentName` | `Pi` | The name the voice agent gives on calls |
| `contacts` | `{}` | Names to E.164 numbers |
| `baseUrl` | `https://api.telnyx.com/v2` | The API. It must use HTTPS, except on localhost. |

Setup also saves `assistantId`, `texmlAppId`, `from`, and `owner`. The extension keeps keys that it does not know.

## Safety and cost

- **Unknown numbers need your OK.** With the default `confirmCalls`, pi shows the number, the TLDR, and the questions before it calls someone who is not you or a contact. Print and JSON modes have no dialog, so pi refuses such a call.
- **Short numbers do not work.** Emergency numbers such as 911 and 112 are not E.164 numbers.
- **The voice agent answers honestly.** Your own calls have no notices in the greeting, and you can turn them off for other people. The voice agent still says that it is an AI, or that the call is recorded, when someone asks.
- **Calls cost money.** Telnyx bills voice minutes and AI Assistant use. `/telnyx cost` shows the prices for your settings, and `maxMinutes` limits each call.
- **Automated calls need consent.** In the US, AI voices count as artificial voices under the TCPA ([FCC 24-17](https://www.fcc.gov/document/fcc-confirms-tcpa-applies-ai-technologies-generate-human-voices)). Check the rules where you and the people you call live.
- **Recording is off** on the voice agent that setup creates. Telnyx records by default, so an assistant you already had may record.

[SECURITY.md](SECURITY.md) says what the extension protects and what it does not.

## Development

```sh
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

The tests use a mock of the Telnyx API on this machine and never call Telnyx. To try a build in pi:

```sh
cargo build --release
pi --extension target/release/pi-rust-telnyx
```

| Path | Contents |
| --- | --- |
| `src/call/` | The call script, dialing, following a call, and questions to pi |
| `src/telnyx/` | The API client. [docs/telnyx-api.md](docs/telnyx-api.md) lists the endpoints. |
| `src/setup/` | Setup plans and the changes they make |
| `src/voice/`, `src/models/`, `src/cost/` | What the settings pages edit and calculate |
| `src/ui/` | The manager, the wizard, the confirm card, the live widget, and the tool rows |
| `src/tools/`, `src/command/` | `phone_call`, `phone_reply`, and `/telnyx` |
| `src/tests/` | Tests of the whole extension |

After a change to the settings or the subcommands, refresh `describe.json` with `PI_EXT_DESCRIBE_UPDATE=1 cargo test describe_json`.

## License

[MIT](LICENSE). Based on [pi-telnyx](https://github.com/yannelli/pi-telnyx) and built with the SDK of [pi-rust-extensions](https://github.com/yannelli/pi-rust-extensions). This is not a Telnyx project.
