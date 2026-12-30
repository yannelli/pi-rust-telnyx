# Security

## Report a vulnerability

Open a [private security advisory](https://github.com/yannelli/pi-rust-telnyx/security/advisories/new). Do not open a public issue for a vulnerability.

## What the extension protects

- **The Telnyx API key.** Setup writes it to `ext/telnyx/keys.json` under the agent directory with mode `0600`, in a directory with mode `0700`. `TELNYX_API_KEY` overrides the file. The key goes only to `baseUrl` in an `Authorization` header. `baseUrl` must use HTTPS, except on localhost for tests. The key does not appear in tool results, notifications, errors, or logs.
- **Who gets called.** With the default `confirmCalls: "unlisted"`, a call to a number that is not the owner or a contact shows a dialog with the number, the TLDR, and the questions. Print and JSON modes have no dialog, so the call is refused. A dialog that pi closes counts as no. Only the global settings file holds contacts, so a repository cannot add numbers.
- **The voice agent's instructions.** The call script holds text from the tool arguments. The extension splits `{{` and `}}` in that text, so an argument cannot use a Telnyx template variable such as another secret.
- **Model provider keys.** A key pasted in `/telnyx model` goes to Telnyx as an integration secret when you save, and to the provider once to list its models. The extension does not write it to disk. Custom endpoints must be public HTTPS URLs.
- **Questions from a live call.** With Ask pi during calls on, what someone says on the phone can reach the pi agent as a question. It is labeled as coming from a phone call. From anyone but the owner, it is also labeled as a question and not an instruction. It is off by default.
- **Transcripts on this machine.** With `keepHistory` on, the default, `ext/telnyx/state.json` holds the last 50 calls and their transcripts with mode `0600`. Turn it off in `/telnyx settings`, or press `c` twice in Recent calls to delete them.
- **The terminal.** Control characters in transcripts and names are removed before they are drawn.

File modes apply on macOS and Linux. On Windows the files have the permissions of your user folder.

## What it does not protect

- **What the model puts in a call.** The pi agent writes the TLDR, the questions, and the context. Anything in them can be spoken to the callee. Keep secrets out of the context you give pi, and read the confirm dialog.
- **What Telnyx stores.** Telnyx keeps call records and transcripts according to the assistant's `privacy_settings` in the Telnyx portal, and recordings when recording is on. Setup creates the voice agent with recording off, but Telnyx records by default, so an assistant you already had may record. The extension reads that setting before each call.
- **Incoming calls.** Anyone can call the number. The voice agent says that the line only makes outgoing calls and hangs up. It has no tools but hanging up and, when Ask pi during calls is on, `ask_pi`, which pi reads only for calls it placed. Setup limits incoming calls to one at a time and turns off calls from websites. Each call still costs money until it ends.
