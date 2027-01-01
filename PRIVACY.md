# Orbit privacy policy

Last updated January 1, 2027. Applies to Orbit for Windows (installer, portable and Microsoft Store), macOS and Linux.

## The short version

Orbit has no account, no telemetry and no server of its own. The developer receives none of your data.

## Text you send to an AI provider

When you pick an action, chat, or ask for something by voice, Orbit sends that text to the AI provider you chose in Settings (for example OpenAI, Anthropic, Google Gemini, OpenRouter or your own OpenAI-compatible server), and only to it. Files you attach in the chat go to the same provider. Opening the menu sends nothing. Before text first goes to a new provider address, Orbit asks you. That provider's own privacy policy then applies to what you send.

With Ollama, Orbit sends the text only to the Ollama program on your own computer. If the model you chose is not installed, Orbit asks Ollama's website for its download size, by the model's name.

## Your voice

Voice commands are off until you turn them on. They always use Google Gemini, whichever provider you chose for text. The microphone is open only while you hold the voice keys or, in the chat, after you click the microphone button until you click it again. The recording goes to Google Gemini, which turns it into text. Orbit does not save the recording.

What you asked is then sent as text to the provider you chose, together with the selected text if your request is about it.

## Computer control

Computer control is experimental and off until you turn it on. It always uses Google Gemini, whichever provider you chose for text. Orbit sends it the task you gave, the steps already done, and the names and positions of the buttons and fields in the front window. It also sends a screenshot when Gemini asks to see the screen, or when the window gives no such list. Orbit does not save these screenshots.

## Read aloud

The online voices come from Google Gemini, which receives the text to be read. Versions before 1.0.10 also offered OpenAI voices; if you picked one, OpenAI receives that text. The voices of your own system need no internet, and the text stays on your computer.

## What stays on your computer

- API keys, encrypted with Windows data protection (DPAPI), the macOS Keychain or your Linux keyring, and sent only to their own provider.
- Settings and your custom actions.
- History, which is off by default. When on, results are kept for 7 days and then deleted. You can clear it in Settings at any time.
- Pictures from Screenshot and Screen text. Orbit sends them nowhere. Only text you then run an action on goes to your provider. Screenshots are saved to a folder only if you ask for it.

To read your selection, Orbit may copy it for a moment and then put your clipboard back. A clipboard manager may record that copy.

Orbit's logs never contain your keys, your selected text, transcripts or screenshots.

## Update checks

Orbit asks GitHub whether a newer version exists when it starts and then once a day. The request says nothing about you or your text; like any web request, it shows GitHub your IP address. You can turn it off in Settings. The Microsoft Store version does not do this: the Store updates it.

## Children

Orbit does not knowingly collect data from anyone, including children.

## Changes and contact

Changes to this policy are published on this page with a new date. Questions: open an issue at [github.com/Yasine8710/orbit/issues](https://github.com/Yasine8710/orbit/issues).
